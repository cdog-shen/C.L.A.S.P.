use std::{os::unix::fs::PermissionsExt, path::PathBuf, process::Stdio, time::Duration};

use share_lib::jc_protocol::ExecutorReadyParams;
use tokio::{
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    time::timeout,
};

use super::{command_environment, read_ready, spawn_log_tasks};
use crate::config::worker::{AllConfigs, InterpreterConfig};

pub struct RunningExecutor {
    pub child: Child,
    pub stream: UnixStream,
    pub ready: ExecutorReadyParams,
    endpoint: PathBuf,
}

impl RunningExecutor {
    pub fn endpoint(&self) -> String {
        self.endpoint.to_string_lossy().into_owned()
    }

    pub async fn terminate(&mut self, timeout_ms: u64) {
        if let Some(id) = self.child.id() {
            unsafe {
                libc::kill(-(id as i32), libc::SIGKILL);
            }
        }
        let _ = timeout(Duration::from_millis(timeout_ms), self.child.wait()).await;
        let _ = tokio::fs::remove_file(&self.endpoint).await;
    }
}

pub async fn spawn(
    config: &AllConfigs,
    interpreter: &str,
    profile: &InterpreterConfig,
    generation: u64,
) -> Result<RunningExecutor, String> {
    tokio::fs::create_dir_all(&config.runtime_dir)
        .await
        .map_err(|error| format!("unable to create IPC runtime directory: {error}"))?;
    tokio::fs::set_permissions(&config.runtime_dir, std::fs::Permissions::from_mode(0o700))
        .await
        .map_err(|error| format!("unable to secure IPC runtime directory: {error}"))?;
    let endpoint = config.runtime_dir.join(format!(
        "{}-{}-{}.sock",
        config.node_id, interpreter, generation
    ));
    let _ = tokio::fs::remove_file(&endpoint).await;
    let listener = UnixListener::bind(&endpoint)
        .map_err(|error| format!("unable to bind {}: {error}", endpoint.display()))?;
    let executor = profile.executor_path(&config.executor_path);
    let mut command = Command::new(&executor);
    command
        .arg("--endpoint")
        .arg(&endpoint)
        .arg("--generation")
        .arg(generation.to_string())
        .arg("--interpreter")
        .arg(interpreter)
        .arg("--script-root")
        .arg(&config.script_dir)
        .arg("--config")
        .arg(&config.executor_config)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command_environment(&mut command, profile);
    let mut child = command
        .spawn()
        .map_err(|error| format!("unable to spawn {}: {error}", executor.display()))?;
    spawn_log_tasks(
        &mut child,
        format!("{}/{}/{}", config.node_id, interpreter, generation),
    );
    let accept = timeout(
        Duration::from_millis(config.executor_startup_timeout_ms),
        listener.accept(),
    );
    let (stream, _) = tokio::select! {
        result = accept => result
            .map_err(|_| "executor IPC accept timed out".to_owned())?
            .map_err(|error| error.to_string())?,
        status = child.wait() => {
            return Err(format!("executor exited before IPC connect: {status:?}"));
        }
    };
    let mut stream = stream;
    let ready = match read_ready(&mut stream, config, interpreter, profile, generation).await {
        Ok(ready) => ready,
        Err(error) => {
            let mut process = RunningExecutor {
                child,
                stream,
                ready: ExecutorReadyParams {
                    generation,
                    interpreter: interpreter.to_owned(),
                    python_version: String::new(),
                    executable: String::new(),
                    prefix: String::new(),
                    base_prefix: String::new(),
                },
                endpoint,
            };
            process.terminate(config.executor_shutdown_timeout_ms).await;
            return Err(error);
        }
    };
    Ok(RunningExecutor {
        child,
        stream,
        ready,
        endpoint,
    })
}
