use share_lib::{data_structure::MailManErr, infrastructure::http_client};

use crate::service::node_registry::NodeRegistry;

pub async fn inspect(
    registry: &NodeRegistry,
    node_id: &str,
    lines: usize,
) -> Result<String, MailManErr<'static, String>> {
    let node = registry.get(node_id).ok_or_else(|| {
        MailManErr::new(
            404,
            "Service: Worker Inspect",
            Some(format!("worker node {node_id} not found")),
            1,
        )
    })?;
    if node.management_url.is_empty() {
        return Err(MailManErr::new(
            503,
            "Service: Worker Inspect",
            Some("worker management URL is not registered".to_owned()),
            1,
        ));
    }
    let base = node.management_url.trim_end_matches('/').to_owned();
    let headers = [("Authorization".to_owned(), format!("uuid {node_id}"))];
    actix_web::web::block(move || {
        http_client::get(
            &format!("{base}/api/manage/inspect?lines={lines}"),
            &headers,
            &[],
        )
    })
    .await
    .map_err(|error| {
        MailManErr::new(
            500,
            "Service: Worker Inspect - Join",
            Some(error.to_string()),
            1,
        )
    })?
}
