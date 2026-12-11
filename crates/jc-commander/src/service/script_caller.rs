use std::{sync::Arc, time::Duration};

use actix_web::HttpResponse;
use serde_json::json;
use share_lib::{
    data_structure::{MailManErr, MailManOk},
    err_mapping::MailManErrResponser,
};
use uuid::Uuid;

use crate::{
    config::server,
    model::job_log::JobLogModel,
    service::{
        completion::CompletionRegistry,
        dispatch::{DbPool, dispatch},
        node_registry::{DispatchRequest, NodeRegistry},
    },
};

pub async fn call_sync(
    request: DispatchRequest,
    db: &DbPool,
    mq: &Arc<lapin::Connection>,
    registry: &NodeRegistry,
    completion: &CompletionRegistry,
) -> Result<HttpResponse, MailManErrResponser> {
    let dispatch_id = Uuid::new_v4();
    let receiver = completion.register(dispatch_id);
    let wait_timeout = request.wait_timeout_ms.unwrap_or(30_000);
    let commander = server::GLOBAL_CONFIG.read().unwrap().subsys_uuid.clone();
    let outcome = match dispatch(
        request,
        "sync",
        Some(dispatch_id),
        commander,
        db,
        mq,
        registry,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            completion.remove(dispatch_id);
            return Err(MailManErrResponser::mapping_from_mme(error));
        }
    };
    if outcome.published == 0 {
        completion.remove(dispatch_id);
        return Err(MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Dispatch - Publish",
            Some(
                json!({
                    "dispatch_id": dispatch_id,
                    "expected": outcome.expected,
                    "published": outcome.published,
                    "failed": outcome.failed,
                })
                .to_string(),
            ),
            1,
        )));
    }
    if let Some(response) = completed_response(dispatch_id, db)? {
        completion.remove(dispatch_id);
        return Ok(response);
    }
    match tokio::time::timeout(Duration::from_millis(wait_timeout), receiver).await {
        Ok(Ok(())) => {
            if let Some(response) = completed_response(dispatch_id, db)? {
                Ok(response)
            } else {
                Err(MailManErrResponser::mapping_from_mme(MailManErr::new(
                    500,
                    "Service: Sync - Result",
                    Some("completion notification arrived without a final dispatch".to_owned()),
                    1,
                )))
            }
        }
        Ok(Err(_)) => Err(MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Sync - Wait",
            Some(dispatch_id.to_string()),
            1,
        ))),
        Err(_) => {
            completion.remove(dispatch_id);
            Err(MailManErrResponser::mapping_from_mme(MailManErr::new(
                504,
                "Service: Sync - Timeout",
                Some(dispatch_id.to_string()),
                1,
            )))
        }
    }
}

pub async fn call_async(
    request: DispatchRequest,
    db: &DbPool,
    mq: &Arc<lapin::Connection>,
    registry: &NodeRegistry,
) -> Result<HttpResponse, MailManErrResponser> {
    let commander = server::GLOBAL_CONFIG.read().unwrap().subsys_uuid.clone();
    let outcome = dispatch(request, "async", None, commander, db, mq, registry)
        .await
        .map_err(MailManErrResponser::mapping_from_mme)?;
    if outcome.failed > 0 {
        return Err(MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Dispatch - Publish",
            Some(
                json!({
                    "dispatch_id": outcome.dispatch_id,
                    "expected": outcome.expected,
                    "published": outcome.published,
                    "failed": outcome.failed,
                })
                .to_string(),
            ),
            1,
        )));
    }
    Ok(HttpResponse::Ok().json(MailManOk::new(
        200,
        "Async task send success",
        Some(outcome.dispatch_id.to_string()),
    )))
}

fn completed_response(
    dispatch_id: Uuid,
    db: &DbPool,
) -> Result<Option<HttpResponse>, MailManErrResponser> {
    let mut conn = db.get().map_err(|error| {
        MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Sync - DB",
            Some(error.to_string()),
            1,
        ))
    })?;
    let job = JobLogModel::get_log_by_id(&dispatch_id.to_string(), &mut conn).map_err(|error| {
        MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Sync - Result",
            Some(error.1),
            1,
        ))
    })?;
    if job.status == 1 {
        return Ok(None);
    }
    if job.status == 2 {
        Ok(Some(HttpResponse::Ok().json(MailManOk::new(
            200,
            "Sync task called success",
            Some(json!(job)),
        ))))
    } else {
        Ok(Some(HttpResponse::InternalServerError().json(
            MailManErr::new(500, "Job execute Error", Some(json!(job)), 1),
        )))
    }
}
