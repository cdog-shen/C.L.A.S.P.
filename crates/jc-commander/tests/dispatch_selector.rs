use std::collections::BTreeSet;

use chrono::Local;
use jc_commander::service::node_registry::{
    DispatchMode, DispatchPolicy, DispatchRequest, NodeRegistry, NodeSelector,
};
use serde_json::json;
use share_lib::jc_protocol::{InterpreterCapability, NodeEventParams, TargetPlatform};

fn event(node_id: &str, platform: TargetPlatform, tags: &[&str], active: u16) -> NodeEventParams {
    NodeEventParams {
        node_id: node_id.to_owned(),
        hostname: node_id.to_owned(),
        platform,
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        interpreters: vec![InterpreterCapability {
            name: "default".to_owned(),
            python_version: "3.14".to_owned(),
            capacity: 2,
            active,
        }],
        capacity: 2,
        active,
        generation: 1,
        state: "ready".to_owned(),
        reported_at: Local::now().to_rfc3339(),
        management_url: "http://127.0.0.1:9007".to_owned(),
    }
}

fn request(mode: DispatchMode, node_count: Option<usize>) -> DispatchRequest {
    DispatchRequest {
        script: "test_print".to_owned(),
        params: json!({}),
        interpreter: "default".to_owned(),
        selector: NodeSelector::default(),
        dispatch: DispatchPolicy { mode, node_count },
        execution_timeout_ms: 1_000,
        wait_timeout_ms: None,
        comment: String::new(),
        cron_id: None,
    }
}

fn registry() -> NodeRegistry {
    let registry = NodeRegistry::new(Vec::new(), 60);
    registry.apply_event(event(
        "unix-a",
        TargetPlatform::Unix,
        &["cloud", "lighthouse"],
        0,
    ));
    registry.apply_event(event(
        "unix-b",
        TargetPlatform::Unix,
        &["cloud", "inventory"],
        0,
    ));
    registry.apply_event(event("nt-a", TargetPlatform::Nt, &["cloud"], 0));
    registry
}

#[test]
fn platform_and_all_any_tags_are_matched() {
    let registry = registry();
    let mut request = request(DispatchMode::Multiple, None);
    request.selector.platform = Some(TargetPlatform::Unix);
    request.selector.tags_all = BTreeSet::from(["cloud".to_owned()]);
    request.selector.tags_any = BTreeSet::from(["inventory".to_owned()]);
    let selected = registry.select(&request).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].node_id, "unix-b");
}

#[test]
fn multiple_returns_all_or_the_requested_snapshot_size() {
    let registry = registry();
    let mut request = request(DispatchMode::Multiple, None);
    request.selector.platform = Some(TargetPlatform::Unix);
    assert_eq!(registry.select(&request).unwrap().len(), 2);
    request.dispatch.node_count = Some(1);
    assert_eq!(registry.select(&request).unwrap().len(), 1);
    request.dispatch.node_count = Some(3);
    assert!(registry.select(&request).is_err());
}

#[test]
fn single_rotates_between_equally_loaded_nodes() {
    let registry = registry();
    let mut request = request(DispatchMode::Single, None);
    request.selector.platform = Some(TargetPlatform::Unix);
    let first = registry.select(&request).unwrap()[0].node_id.clone();
    let second = registry.select(&request).unwrap()[0].node_id.clone();
    assert_ne!(first, second);
}

#[test]
fn offline_draining_and_busy_nodes_are_not_selected() {
    let registry = registry();
    let mut draining = event("unix-a", TargetPlatform::Unix, &["cloud"], 0);
    draining.state = "draining".to_owned();
    registry.apply_event(draining);
    registry.apply_event(event("unix-b", TargetPlatform::Unix, &["cloud"], 2));
    let mut request = request(DispatchMode::Single, None);
    request.selector.platform = Some(TargetPlatform::Unix);
    request.selector.tags_all = BTreeSet::from(["cloud".to_owned()]);
    request.selector.node_ids = BTreeSet::from(["unix-a".to_owned(), "unix-b".to_owned()]);
    assert!(registry.select(&request).is_err());
}
