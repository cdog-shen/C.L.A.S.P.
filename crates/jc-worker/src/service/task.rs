use chrono::Local;
use share_lib::{data_structure::MailManErr, jc_protocol::*};

use crate::{
    config::worker::AllConfigs,
    infra::{executor::ExecutorPools, mq_consumer::QueueGuard, report::ReportPublisher},
};

pub async fn execute(
    payload: &[u8],
    config: &AllConfigs,
    pools: &ExecutorPools,
    reports: &ReportPublisher,
) -> Result<(), MailManErr<'static, String>> {
    let request = match serde_json::from_slice::<JsonRpcRequest>(payload) {
        Ok(request) => request,
        Err(error) => {
            log::error!("Invalid JC task JSON-RPC payload: {error}");
            return Ok(());
        }
    };
    let id = request.id.clone();
    if let Err(error) = request.validate() {
        return reports.finished(&JsonRpcResponse::error(id, error)).await;
    }
    let run_id = match &id {
        Some(JsonRpcId::String(run_id)) => run_id.clone(),
        _ => {
            log::error!("JC task request has no string ID");
            return Ok(());
        }
    };
    let params = match request.params::<TaskExecuteParams>() {
        Ok(params)
            if request.method == METHOD_TASK_EXECUTE
                && params.run_id == run_id
                && params.node_id == config.node_id
                && params.params.is_object()
                && params.execution_timeout_ms > 0 =>
        {
            params
        }
        Ok(_) => {
            let response = JsonRpcResponse::error(
                id,
                JsonRpcError::new(INVALID_PARAMS, "invalid JC task target or params", None),
            );
            return reports.finished(&response).await;
        }
        Err(error) => {
            let response = JsonRpcResponse::error(id, error);
            return reports.finished(&response).await;
        }
    };

    let _queue_guard = QueueGuard::new(&params.exec_type);
    reports
        .started(&TaskStartedParams {
            run_id: params.run_id.clone(),
            dispatch_id: params.dispatch_id.clone(),
            node_id: params.node_id.clone(),
            executor_generation: 0,
            interpreter: params.interpreter.clone(),
            started_at: Local::now().to_rfc3339(),
        })
        .await?;
    let response = match pools.execute(params).await {
        Ok(result) => JsonRpcResponse::success(run_id, &result).map_err(|error| {
            MailManErr::new(500, "Service: task report", Some(error.to_string()), 1)
        })?,
        Err(error) => JsonRpcResponse::error(Some(JsonRpcId::String(run_id)), error),
    };
    reports.finished(&response).await
}
