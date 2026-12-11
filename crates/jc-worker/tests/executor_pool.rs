#![cfg(target_os = "linux")]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use jc_worker::{
    config::worker::{AllConfigs, InterpreterConfig},
    infra::executor::ExecutorPools,
};
use serde_json::json;
use share_lib::jc_protocol::{EXECUTION_TIMEOUT, RunOutcome, TaskExecuteParams};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("jc-worker-{}-{nonce}", std::process::id()));
        fs::create_dir_all(path.join("script/util")).unwrap();
        fs::write(path.join("script/util/__init__.py"), "").unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn params(
    run_id: &str,
    script: &str,
    timeout_ms: u64,
    script_params: serde_json::Value,
) -> TaskExecuteParams {
    TaskExecuteParams {
        run_id: run_id.to_owned(),
        dispatch_id: format!("dispatch-{run_id}"),
        commander: "commander".to_owned(),
        node_id: "node".to_owned(),
        script: script.to_owned(),
        params: script_params,
        interpreter: "default".to_owned(),
        exec_type: "async".to_owned(),
        execution_timeout_ms: timeout_ms,
        comment: String::new(),
        executor_generation: None,
    }
}

#[tokio::test]
#[ignore = "requires uv and a built jc-executor binary"]
async fn hard_timeout_kills_the_process_group_and_recovers() {
    let root = TempDir::new();
    let venv = root.0.join("venv");
    let status = Command::new("uv")
        .args([
            "venv",
            venv.to_str().unwrap(),
            "--python",
            "/usr/bin/python3",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let executor = std::env::var("JC_EXECUTOR_BIN").expect("JC_EXECUTOR_BIN must be set");
    assert!(Path::new(&executor).exists());
    let executor_config = root.0.join("executor.toml");
    fs::write(
        &executor_config,
        "[server_config]\nlog_path = 'executor.log'\nlog_level = 'INFO'\n",
    )
    .unwrap();

    fs::create_dir_all(root.0.join("script/sample")).unwrap();
    fs::write(
        root.0.join("script/sample/sample_sleep.py"),
        "import pathlib, subprocess, time\ndef run_task(params):\n    child = subprocess.Popen(['sleep', '30'])\n    pathlib.Path(params['pid_file']).write_text(str(child.pid))\n    time.sleep(30)\n    return {'code': 200, 'msg': 'unexpected', 'data': {}}\n",
    )
    .unwrap();
    fs::write(
        root.0.join("script/sample/sample_ok.py"),
        "def run_task(params):\n    return {'code': 200, 'msg': 'ok', 'data': {'ok': True}}\n",
    )
    .unwrap();

    let config = AllConfigs {
        node_id: "node".to_owned(),
        tags: BTreeSet::new(),
        script_dir: root.0.join("script"),
        executor_path: executor,
        executor_config,
        runtime_dir: root.0.join("runtime"),
        executor_startup_timeout_ms: 10_000,
        executor_dispatch_timeout_ms: 10_000,
        executor_shutdown_timeout_ms: 2_000,
        executor_restart_backoff_ms: 50,
        interpreters: BTreeMap::from([(
            "default".to_owned(),
            InterpreterConfig {
                home: venv,
                executable: None,
                executor_binary: None,
                requirements: None,
                pool_size: 1,
            },
        )]),
        ..AllConfigs::default()
    };
    let pools = ExecutorPools::start(Arc::new(config)).await.unwrap();
    let processes = pools.processes();
    assert_eq!(processes.len(), 1);
    assert_eq!(processes[0].state, "ready");
    assert_eq!(processes[0].generation, 1);
    assert!(processes[0].pid.is_some());
    assert!(!processes[0].endpoint.is_empty());
    let pid_file = root.0.join("child.pid");
    let error = pools
        .execute(params(
            "sleep",
            "sample_sleep",
            500,
            json!({"pid_file": pid_file.to_string_lossy()}),
        ))
        .await
        .unwrap_err();
    assert_eq!(error.code, EXECUTION_TIMEOUT);
    let child_pid = fs::read_to_string(&pid_file)
        .unwrap()
        .parse::<i32>()
        .unwrap();
    let output = Command::new("sh")
        .args([
            "-c",
            &format!("if [ -d /proc/{child_pid} ]; then cat /proc/{child_pid}/stat; fi"),
        ])
        .output()
        .unwrap();
    let stat = String::from_utf8(output.stdout).unwrap();
    assert!(
        stat.is_empty() || stat.split_whitespace().nth(2) == Some("Z"),
        "{stat}"
    );

    let recovered = pools
        .execute(params("ok", "sample_ok", 2_000, json!({})))
        .await
        .unwrap();
    assert_eq!(recovered.outcome, RunOutcome::Success);
    let processes = pools.processes();
    assert_eq!(processes[0].generation, 2);
    assert_eq!(processes[0].state, "ready");
    assert!(processes[0].healthy);
    pools.shutdown().await;
}
