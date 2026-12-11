use chrono::Local;
use diesel::{
    Connection, PgConnection,
    r2d2::{ConnectionManager, Pool},
};
use serde_json::json;
use share_lib::{data_structure::MailManErr, infrastructure::mq_client, jc_protocol::*};
use uuid::Uuid;

use crate::{
    model::job_log::{JobLogInfo, JobLogModel},
    service::{
        node_registry::{DispatchRequest, NodeRegistry},
        report,
    },
};

pub type DbPool = Pool<ConnectionManager<PgConnection>>;

#[derive(Debug, Clone)]
pub struct DispatchOutcome {
    pub dispatch_id: Uuid,
    pub expected: usize,
    pub published: usize,
    pub failed: usize,
}

pub async fn dispatch(
    request: DispatchRequest,
    exec_type: &str,
    dispatch_id: Option<Uuid>,
    commander_uuid: String,
    db: &DbPool,
    mq: &lapin::Connection,
    registry: &NodeRegistry,
) -> Result<DispatchOutcome, MailManErr<'static, String>> {
    let nodes = registry.select(&request).map_err(|error| {
        let code = if error.contains("worker node") || error.contains("online worker") {
            503
        } else {
            400
        };
        MailManErr::new(code, "Service: Dispatch - Select", Some(error), 1)
    })?;
    let dispatch_id = dispatch_id.unwrap_or_else(Uuid::new_v4);
    let timeout_ms = i64::try_from(request.execution_timeout_ms).map_err(|_| {
        MailManErr::new(
            400,
            "Service: Dispatch",
            Some("execution timeout is too large".to_owned()),
            1,
        )
    })?;
    let now = Local::now().naive_local();
    let dispatch_config = json!({
        "selector": &request.selector,
        "dispatch": &request.dispatch,
    });
    let parent = JobLogInfo {
        id: Some(dispatch_id.to_string()),
        script: Some(request.script.clone()),
        exec_type: Some(exec_type.to_owned()),
        commander: Some(commander_uuid.clone()),
        worker: Some(String::new()),
        status: Some(1),
        params: Some(request.params.clone()),
        result: Some("{}".to_owned()),
        finish_time: Some(String::new()),
        update_time: Some(now),
        comment: Some(request.comment.clone()),
        parent_id: None,
        cron_id: request.cron_id.clone(),
        interpreter: Some(request.interpreter.clone()),
        platform: None,
        dispatch_config: Some(dispatch_config.clone()),
        expected_count: Some(nodes.len() as i32),
        execution_timeout_ms: Some(timeout_ms),
    };
    let children = nodes
        .iter()
        .map(|node| {
            let run_id = Uuid::new_v4();
            let info = JobLogInfo {
                id: Some(run_id.to_string()),
                script: Some(request.script.clone()),
                exec_type: Some(exec_type.to_owned()),
                commander: Some(commander_uuid.clone()),
                worker: Some(node.node_id.clone()),
                status: Some(1),
                params: Some(request.params.clone()),
                result: Some("{}".to_owned()),
                finish_time: Some(String::new()),
                update_time: Some(now),
                comment: Some(request.comment.clone()),
                parent_id: Some(dispatch_id.to_string()),
                cron_id: request.cron_id.clone(),
                interpreter: Some(request.interpreter.clone()),
                platform: Some(node.platform.clone()),
                dispatch_config: Some(dispatch_config.clone()),
                expected_count: Some(1),
                execution_timeout_ms: Some(timeout_ms),
            };
            (run_id, node.clone(), info)
        })
        .collect::<Vec<_>>();

    let mut conn = db.get().map_err(|error| {
        MailManErr::new(500, "Service: Dispatch - DB", Some(error.to_string()), 1)
    })?;
    let mut captured = None;
    conn.transaction::<(), diesel::result::Error, _>(|tx| {
        let records = std::iter::once(&parent).chain(children.iter().map(|(_, _, info)| info));
        for record in records {
            if let Err(error) = JobLogModel::new_log(record, tx) {
                captured = Some(error);
                return Err(diesel::result::Error::RollbackTransaction);
            }
        }
        Ok(())
    })
    .map_err(|error| {
        let message = captured
            .map(|error| error.1)
            .unwrap_or_else(|| error.to_string());
        MailManErr::new(500, "Service: Dispatch - Insert", Some(message), 1)
    })?;

    let channel = mq.create_channel().await.map_err(|error| {
        MailManErr::new(500, "Service: Dispatch - MQ", Some(error.to_string()), 1)
    })?;
    let exchange = format!("{}.dispatch", queue_prefix());
    let mut published = 0;
    let mut failed = 0;
    for (run_id, node, _) in &children {
        let params = TaskExecuteParams {
            run_id: run_id.to_string(),
            dispatch_id: dispatch_id.to_string(),
            commander: commander_uuid.clone(),
            node_id: node.node_id.clone(),
            script: request.script.clone(),
            params: request.params.clone(),
            interpreter: request.interpreter.clone(),
            exec_type: exec_type.to_owned(),
            execution_timeout_ms: request.execution_timeout_ms,
            comment: request.comment.clone(),
            executor_generation: None,
        };
        let message = JsonRpcRequest::new(run_id.to_string(), METHOD_TASK_EXECUTE, &params)
            .map_err(|error| {
                MailManErr::new(
                    500,
                    "Service: Dispatch - Serialize",
                    Some(error.to_string()),
                    1,
                )
            })?;
        let routing_key = format!(
            "{}.{}",
            node.node_id,
            if exec_type == "sync" { "sync" } else { "async" }
        );
        match mq_client::publish_json_confirm(&channel, &exchange, &routing_key, &message).await {
            Ok(()) => published += 1,
            Err(error) => {
                failed += 1;
                let rpc_error = JsonRpcError::with_data(
                    INTERNAL_ERROR,
                    "task publish failed",
                    json!({"detail": error.msg}),
                );
                let info = terminal_info(
                    &run_id.to_string(),
                    0,
                    serde_json::to_string(&rpc_error).unwrap_or_else(|_| "{}".to_owned()),
                );
                if let Err(error) = db
                    .get()
                    .map_err(|error| (0, error.to_string()))
                    .and_then(|mut conn| JobLogModel::update_log(&info, &mut conn))
                {
                    log::error!("Unable to mark unpublished run failed: {}", error.1);
                }
            }
        }
    }
    drop(conn);
    if failed > 0 {
        report::aggregate_parent(db, &dispatch_id.to_string())?;
    }
    Ok(DispatchOutcome {
        dispatch_id,
        expected: children.len(),
        published,
        failed,
    })
}

pub fn terminal_info(run_id: &str, status: i16, result: String) -> JobLogInfo {
    JobLogInfo {
        id: Some(run_id.to_owned()),
        script: None,
        exec_type: None,
        commander: None,
        worker: None,
        status: Some(status),
        params: None,
        result: Some(result),
        finish_time: Some(
            Local::now()
                .naive_local()
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string(),
        ),
        update_time: Some(Local::now().naive_local()),
        comment: None,
        parent_id: None,
        cron_id: None,
        interpreter: None,
        platform: None,
        dispatch_config: None,
        expected_count: None,
        execution_timeout_ms: None,
    }
}

fn queue_prefix() -> String {
    crate::config::server::GLOBAL_CONFIG
        .read()
        .unwrap()
        .mq_queue_prefix
        .clone()
}
