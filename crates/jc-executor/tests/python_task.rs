use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use jc_executor::service::python_task::{execute, initialize_python, resolve_script_path};
use serde_json::json;
use share_lib::jc_protocol::{RunOutcome, TaskExecuteParams};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("jc-executor-{}-{nonce}", std::process::id()));
        fs::create_dir_all(path.join("util")).unwrap();
        fs::write(path.join("util/__init__.py"), "").unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn params(script: &str) -> TaskExecuteParams {
    TaskExecuteParams {
        run_id: "run-1".to_owned(),
        dispatch_id: "dispatch-1".to_owned(),
        commander: "commander".to_owned(),
        node_id: "node".to_owned(),
        script: script.to_owned(),
        params: json!({"value": 3}),
        interpreter: "default".to_owned(),
        exec_type: "sync".to_owned(),
        execution_timeout_ms: 1_000,
        comment: String::new(),
        executor_generation: Some(1),
    }
}

#[test]
fn script_paths_cannot_escape_the_root() {
    let root = TempDir::new();
    assert!(resolve_script_path(&root.0, "../secret").is_err());
    assert!(resolve_script_path(&root.0, "a/b").is_err());
    assert!(resolve_script_path(&root.0, "missing_script").is_err());
}

#[test]
fn python_results_and_exceptions_are_structured() {
    let root = TempDir::new();
    fs::create_dir_all(root.0.join("sample")).unwrap();
    fs::write(
        root.0.join("sample/sample_ok.py"),
        "def run_task(params):\n    print('diagnostic noise')\n    return {'code': 200, 'msg': 'ok', 'data': {'value': params['value']}}\n",
    )
    .unwrap();
    fs::write(
        root.0.join("sample/dot_ok.py"),
        "def run_task(params):\n    return {'code': 200, 'msg': 'dot', 'data': {'value': params['value']}}\n",
    )
    .unwrap();
    fs::write(
        root.0.join("sample/sample_business.py"),
        "def run_task(params):\n    return {'code': 409, 'msg': 'conflict', 'data': {'value': params['value']}}\n",
    )
    .unwrap();
    fs::write(
        root.0.join("sample/sample_exception.py"),
        "def run_task(params):\n    raise ValueError('bad value')\n",
    )
    .unwrap();

    initialize_python(&root.0, 1, "default").unwrap();
    let success = execute(&params("sample_ok"), &root.0, 1);
    assert_eq!(success.outcome, RunOutcome::Success);
    assert_eq!(success.data, json!({"value": 3}));
    let dotted = execute(&params("sample.dot_ok"), &root.0, 1);
    assert_eq!(dotted.outcome, RunOutcome::Success);
    assert_eq!(dotted.msg, "dot");

    let business = execute(&params("sample_business"), &root.0, 1);
    assert_eq!(business.outcome, RunOutcome::BusinessError);
    assert_eq!(business.code, 409);

    let exception = execute(&params("sample_exception"), &root.0, 1);
    assert_eq!(exception.outcome, RunOutcome::PythonException);
    let error = exception.error.unwrap();
    assert_eq!(error.kind, "ValueError");
    assert!(error.traceback.unwrap().contains("bad value"));
}
