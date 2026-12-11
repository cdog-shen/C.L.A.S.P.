use jc_commander::service::node_registry::{DispatchRequest, NodeRegistry};
use serde_json::json;

fn request_with_timeout(value: serde_json::Value) -> DispatchRequest {
    serde_json::from_value(json!({
        "script": "test_print",
        "params": {},
        "execution_timeout_ms": value,
    }))
    .unwrap()
}

#[test]
fn missing_and_null_execution_timeouts_use_the_default() {
    let missing: DispatchRequest = serde_json::from_value(json!({
        "script": "test_print",
        "params": {},
    }))
    .unwrap();
    assert_eq!(missing.execution_timeout_ms, 30_000);

    let null = request_with_timeout(serde_json::Value::Null);
    assert_eq!(null.execution_timeout_ms, 30_000);
}

#[test]
fn zero_execution_timeout_is_rejected() {
    let zero = request_with_timeout(json!(0));
    let registry = NodeRegistry::new(Vec::new(), 60);
    let error = registry.select(&zero).unwrap_err();
    assert!(error.contains("positive"));
}
