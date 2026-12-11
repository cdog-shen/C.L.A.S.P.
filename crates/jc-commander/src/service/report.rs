use chrono::Local;
use diesel::{Connection, PgConnection};
use serde_json::{Value, json};
use share_lib::{data_structure::MailManErr, jc_protocol::*};
use uuid::Uuid;

use crate::{
    model::job_log::{JobLogInfo, JobLogModel},
    service::{
        completion::CompletionRegistry,
        dispatch::{DbPool, terminal_info},
        node_registry::NodeRegistry,
    },
};

pub fn apply_node_event(
    event: NodeEventParams,
    db: &DbPool,
    registry: &NodeRegistry,
) -> Result<(), MailManErr<'static, String>> {
    let node = NodeRegistry::model_from_event(event);
    let mut conn = db.get().map_err(|error| {
        MailManErr::new(500, "Service: Node Report - DB", Some(error.to_string()), 1)
    })?;
    node.upsert(&mut conn)
        .map_err(|error| MailManErr::new(500, "Service: Node Report - Update", Some(error.1), 1))?;
    registry.apply_model(node);
    Ok(())
}

pub fn apply_started(
    params: TaskStartedParams,
    db: &DbPool,
) -> Result<(), MailManErr<'static, String>> {
    let mut conn = db.get().map_err(|error| {
        MailManErr::new(
            500,
            "Service: Task Started - DB",
            Some(error.to_string()),
            1,
        )
    })?;
    let current = JobLogModel::get_log_by_id(&params.run_id, &mut conn).map_err(|error| {
        MailManErr::new(
            if error.0 == 1 { 400 } else { 500 },
            "Service: Task Started - Get",
            Some(error.1),
            1,
        )
    })?;
    if current.status != 1 {
        return Ok(());
    }
    let info = JobLogInfo {
        id: Some(params.run_id),
        script: None,
        exec_type: None,
        commander: None,
        worker: Some(params.node_id),
        status: Some(1),
        params: None,
        result: None,
        finish_time: None,
        update_time: Some(Local::now().naive_local()),
        comment: None,
        parent_id: None,
        cron_id: None,
        interpreter: Some(params.interpreter),
        platform: None,
        dispatch_config: None,
        expected_count: None,
        execution_timeout_ms: None,
    };
    JobLogModel::update_log(&info, &mut conn)
        .map(|_| ())
        .map_err(|error| MailManErr::new(500, "Service: Task Started - Update", Some(error.1), 1))
}

pub fn apply_final(
    response: JsonRpcResponse,
    db: &DbPool,
    completion: &CompletionRegistry,
) -> Result<(), MailManErr<'static, String>> {
    response.validate().map_err(|error| {
        MailManErr::new(400, "Service: Task Report", Some(error.to_string()), 1)
    })?;
    let run_id = match response.id.clone() {
        Some(JsonRpcId::String(id)) => id,
        _ => {
            return Err(MailManErr::new(
                400,
                "Service: Task Report",
                Some("final response has no string run ID".to_owned()),
                1,
            ));
        }
    };
    let (status, result) = match response.error {
        Some(error) => (
            0,
            serde_json::to_string(&error).map_err(|error| {
                MailManErr::new(
                    500,
                    "Service: Task Report - Serialize",
                    Some(error.to_string()),
                    1,
                )
            })?,
        ),
        None => {
            let result = response
                .decode_result::<TaskResultData>()
                .map_err(|error| {
                    MailManErr::new(
                        400,
                        "Service: Task Report - Result",
                        Some(error.to_string()),
                        1,
                    )
                })?;
            if result.run_id != run_id {
                return Err(MailManErr::new(
                    400,
                    "Service: Task Report - Result",
                    Some("response run ID mismatch".to_owned()),
                    1,
                ));
            }
            let status = if result.outcome == RunOutcome::Success && result.code == 200 {
                2
            } else {
                0
            };
            (
                status,
                serde_json::to_string(&result).map_err(|error| {
                    MailManErr::new(
                        500,
                        "Service: Task Report - Serialize",
                        Some(error.to_string()),
                        1,
                    )
                })?,
            )
        }
    };
    let mut conn = db.get().map_err(|error| {
        MailManErr::new(500, "Service: Task Report - DB", Some(error.to_string()), 1)
    })?;
    let mut captured = None;
    let finalized = conn
        .transaction::<Option<String>, diesel::result::Error, _>(|tx| {
            let current = match JobLogModel::get_log_by_id_for_update(&run_id, tx) {
                Ok(current) => current,
                Err(error) => {
                    captured = Some(error);
                    return Err(diesel::result::Error::RollbackTransaction);
                }
            };
            if current.status != 1 {
                if current.result != result {
                    log::warn!("Conflicting duplicate final report for run {run_id}");
                }
                return Ok(None);
            }
            let info = terminal_info(&run_id, status, result.clone());
            if let Err(error) = JobLogModel::update_log(&info, tx) {
                captured = Some(error);
                return Err(diesel::result::Error::RollbackTransaction);
            }
            aggregate_parent_tx(tx, &current.parent_id.unwrap_or_default()).map_err(|error| {
                captured = Some(error);
                diesel::result::Error::RollbackTransaction
            })
        })
        .map_err(|error| {
            let (code, message) = captured
                .map(|error| (if error.0 == 1 { 400 } else { 500 }, error.1))
                .unwrap_or_else(|| (500, error.to_string()));
            MailManErr::new(code, "Service: Task Report - Commit", Some(message), 1)
        })?;
    if let Some(dispatch_id) = finalized
        && let Ok(dispatch_id) = Uuid::parse_str(&dispatch_id)
    {
        completion.complete(dispatch_id);
    }
    Ok(())
}

pub fn aggregate_parent(db: &DbPool, dispatch_id: &str) -> Result<(), MailManErr<'static, String>> {
    let mut conn = db.get().map_err(|error| {
        MailManErr::new(
            500,
            "Service: Dispatch Aggregate - DB",
            Some(error.to_string()),
            1,
        )
    })?;
    let mut captured = None;
    conn.transaction::<(), diesel::result::Error, _>(|tx| {
        aggregate_parent_tx(tx, dispatch_id)
            .map(|_| ())
            .map_err(|error| {
                captured = Some(error);
                diesel::result::Error::RollbackTransaction
            })
    })
    .map_err(|error| {
        let message = captured
            .map(|error| error.1)
            .unwrap_or_else(|| error.to_string());
        MailManErr::new(500, "Service: Dispatch Aggregate", Some(message), 1)
    })
}

pub fn aggregate_result(children: &[JobLogModel], expected_count: i32) -> (i16, String) {
    let succeeded = children.iter().filter(|child| child.status == 2).count();
    let failed = children.len() - succeeded;
    let status = if failed == 0 { 2 } else { 0 };
    if children.len() == 1 {
        return (status, children[0].result.clone());
    }
    let runs = children
        .iter()
        .map(|child| {
            json!({
                "id": child.id,
                "node_id": child.worker,
                "status": child.status,
                "result": serde_json::from_str::<Value>(&child.result)
                    .unwrap_or_else(|_| Value::String(child.result.clone())),
            })
        })
        .collect::<Vec<_>>();
    let result = json!({
        "code": if status == 2 { 200 } else { 500 },
        "msg": if status == 2 { "all node runs succeeded" } else { "one or more node runs failed" },
        "data": {
            "expected": expected_count,
            "succeeded": succeeded,
            "failed": failed,
            "runs": runs,
        }
    });
    (status, result.to_string())
}

fn aggregate_parent_tx(
    conn: &mut PgConnection,
    dispatch_id: &str,
) -> Result<Option<String>, (u8, String)> {
    if dispatch_id.is_empty() {
        return Ok(None);
    }
    let parent = JobLogModel::get_log_by_id_for_update(dispatch_id, conn)?;
    if parent.status != 1 {
        return Ok(None);
    }
    let children = JobLogModel::get_children(dispatch_id, conn)?;
    if children.is_empty() || children.iter().any(|child| child.status == 1) {
        return Ok(None);
    }
    let (status, result) = aggregate_result(&children, parent.expected_count);
    let info = terminal_info(&parent.id, status, result);
    JobLogModel::update_log(&info, conn)?;
    Ok(Some(dispatch_id.to_owned()))
}
