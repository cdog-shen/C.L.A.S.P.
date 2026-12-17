use actix_web::{HttpResponse, web};
use serde::Deserialize;
use share_lib::{data_structure::MailManOk, err_mapping::MailManErrResponser};

use crate::{infra::worker_manage, service::node_registry::NodeRegistry};

#[derive(Debug, Deserialize)]
pub struct NodeFilter {
    node_id: Option<String>,
    platform: Option<String>,
    state: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct InspectRequest {
    node_id: String,
    lines: Option<usize>,
}

pub async fn list(
    filter: web::Query<NodeFilter>,
    registry: web::Data<std::sync::Arc<NodeRegistry>>,
) -> Result<HttpResponse, MailManErrResponser> {
    let filter = filter.into_inner();
    let nodes = registry
        .list()
        .into_iter()
        .filter(|node| {
            filter.node_id.as_ref().is_none_or(|id| &node.node_id == id)
                && filter
                    .platform
                    .as_ref()
                    .is_none_or(|platform| &node.platform == platform)
                && filter
                    .state
                    .as_ref()
                    .is_none_or(|state| &node.state == state)
        })
        .collect::<Vec<_>>();
    Ok(HttpResponse::Ok().json(MailManOk::new(200, "Service: Worker Nodes", Some(nodes))))
}

pub async fn inspect(
    request: web::Query<InspectRequest>,
    registry: web::Data<std::sync::Arc<NodeRegistry>>,
) -> Result<HttpResponse, MailManErrResponser> {
    let request = request.into_inner();
    let body = worker_manage::inspect(&registry, &request.node_id, request.lines.unwrap_or(200))
        .await
        .map_err(MailManErrResponser::mapping_from_mme)?;
    Ok(HttpResponse::Ok()
        .content_type("application/json")
        .body(body))
}
