use chrono::Local;
use jc_commander::{model::job_log::JobLogModel, service::report::aggregate_result};
use serde_json::{Value, json};

fn run(id: &str, status: i16, code: i64) -> JobLogModel {
    JobLogModel {
        id: id.to_owned(),
        script: "test_print".to_owned(),
        exec_type: "async".to_owned(),
        commander: "commander".to_owned(),
        worker: format!("node-{id}"),
        status,
        params: json!({}),
        result: json!({"code": code, "msg": "done", "data": {"id": id}}).to_string(),
        finish_time: String::new(),
        update_time: Local::now().naive_local(),
        comment: String::new(),
        parent_id: Some("dispatch".to_owned()),
        cron_id: None,
        interpreter: "default".to_owned(),
        platform: Some("unix".to_owned()),
        dispatch_config: json!({}),
        expected_count: 1,
        execution_timeout_ms: 1_000,
    }
}

#[test]
fn single_run_preserves_the_original_result() {
    let runs = vec![run("a", 2, 200)];
    let (status, result) = aggregate_result(&runs, 1);
    assert_eq!(status, 2);
    assert_eq!(result, runs[0].result);
}

#[test]
fn multiple_runs_aggregate_counts_and_nested_results() {
    let runs = vec![run("a", 2, 200), run("b", 2, 200)];
    let (status, result) = aggregate_result(&runs, 2);
    assert_eq!(status, 2);
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(result["code"], 200);
    assert_eq!(result["data"]["succeeded"], 2);
    assert_eq!(result["data"]["runs"].as_array().unwrap().len(), 2);
}

#[test]
fn any_failed_node_marks_the_dispatch_failed() {
    let runs = vec![run("a", 2, 200), run("b", 0, 500)];
    let (status, result) = aggregate_result(&runs, 2);
    assert_eq!(status, 0);
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(result["code"], 500);
    assert_eq!(result["data"]["failed"], 1);
}
