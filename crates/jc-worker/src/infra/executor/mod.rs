#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering},
    },
    time::Duration,
};

use share_lib::jc_protocol::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Child,
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};

use crate::config::worker::{AllConfigs, InterpreterConfig};

type ExecutionResult = Result<TaskResultData, JsonRpcError>;

enum PoolCommand {
    Execute {
        params: Box<TaskExecuteParams>,
        response: oneshot::Sender<ExecutionResult>,
    },
    Shutdown(oneshot::Sender<()>),
}

struct PoolSlot {
    sender: mpsc::Sender<PoolCommand>,
    healthy: Arc<AtomicBool>,
    info: Arc<Mutex<ExecutorProcessInfo>>,
}

pub struct ExecutorPool {
    interpreter: String,
    python_version: String,
    slots: Vec<PoolSlot>,
    next: AtomicUsize,
    active: Arc<AtomicU16>,
    dispatch_timeout: Duration,
}

impl ExecutorPool {
    async fn start(
        config: Arc<AllConfigs>,
        interpreter: String,
        profile: InterpreterConfig,
    ) -> Result<Self, String> {
        let mut slots = Vec::with_capacity(profile.pool_size as usize);
        let mut ready = Vec::with_capacity(profile.pool_size as usize);
        let active = Arc::new(AtomicU16::new(0));
        for (slot_index, _) in (0..profile.pool_size).enumerate() {
            let (sender, receiver) = mpsc::channel(1);
            let healthy = Arc::new(AtomicBool::new(false));
            let info = Arc::new(Mutex::new(ExecutorProcessInfo {
                interpreter: interpreter.clone(),
                slot: slot_index as u16,
                generation: 1,
                healthy: false,
                state: "starting".to_owned(),
                pid: None,
                endpoint: String::new(),
                python_version: String::new(),
                executable: String::new(),
                prefix: String::new(),
                current_run_id: None,
            }));
            let (ready_sender, ready_receiver) = oneshot::channel();
            let actor = ExecutorActor {
                config: config.clone(),
                interpreter: interpreter.clone(),
                profile: profile.clone(),
                generation: 1,
                receiver,
                healthy: healthy.clone(),
                ready: Some(ready_sender),
                info: info.clone(),
            };
            tokio::spawn(actor.run());
            slots.push(PoolSlot {
                sender,
                healthy,
                info,
            });
            ready.push(ready_receiver);
        }
        let startup = Duration::from_millis(config.executor_startup_timeout_ms);
        let mut python_version = None;
        for receiver in ready {
            let initial = timeout(startup, receiver)
                .await
                .map_err(|_| format!("interpreter {interpreter} executor startup timed out"))?
                .map_err(|_| {
                    format!("interpreter {interpreter} executor startup was cancelled")
                })??;
            if let Some(version) = &python_version {
                if version != &initial.python_version {
                    return Err(format!(
                        "interpreter {interpreter} executors report different Python versions"
                    ));
                }
            } else {
                python_version = Some(initial.python_version);
            }
        }
        Ok(Self {
            interpreter,
            python_version: python_version
                .ok_or_else(|| "executor pool has no Python version".to_owned())?,
            slots,
            next: AtomicUsize::new(0),
            active,
            dispatch_timeout: Duration::from_millis(config.executor_dispatch_timeout_ms),
        })
    }

    fn healthy_capacity(&self) -> u16 {
        self.slots
            .iter()
            .filter(|slot| slot.healthy.load(Ordering::Relaxed))
            .count() as u16
    }

    fn capability(&self) -> InterpreterCapability {
        InterpreterCapability {
            name: self.interpreter.clone(),
            python_version: self.python_version.clone(),
            capacity: self.healthy_capacity(),
            active: self.active.load(Ordering::Relaxed),
        }
    }

    fn processes(&self) -> Vec<ExecutorProcessInfo> {
        self.slots
            .iter()
            .map(|slot| slot.info.lock().unwrap().clone())
            .collect()
    }

    async fn execute(&self, mut params: TaskExecuteParams) -> ExecutionResult {
        if self.slots.is_empty() {
            return Err(JsonRpcError::new(
                EXECUTOR_UNAVAILABLE,
                "interpreter has no executor slots",
                Some(self.interpreter.clone()),
            ));
        }
        self.active.fetch_add(1, Ordering::Relaxed);
        let result = self.execute_inner(&mut params).await;
        self.active.fetch_sub(1, Ordering::Relaxed);
        result
    }

    async fn execute_inner(&self, params: &mut TaskExecuteParams) -> ExecutionResult {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        let mut selected = None;
        let mut command = None;
        for offset in 0..self.slots.len() {
            let index = (start + offset) % self.slots.len();
            let slot = &self.slots[index];
            if !slot.healthy.load(Ordering::Relaxed) {
                continue;
            }
            if command.is_none() {
                let (response, receiver) = oneshot::channel();
                command = Some((
                    PoolCommand::Execute {
                        params: Box::new(params.clone()),
                        response,
                    },
                    receiver,
                ));
            }
            let (current, receiver) = command.take().unwrap();
            match slot.sender.try_send(current) {
                Ok(()) => {
                    selected = Some(receiver);
                    break;
                }
                Err(mpsc::error::TrySendError::Full(current)) => {
                    command = Some((current, receiver));
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    slot.healthy.store(false, Ordering::Relaxed);
                    command = None;
                }
            }
        }
        if selected.is_none() && command.is_none() {
            let (response, receiver) = oneshot::channel();
            command = Some((
                PoolCommand::Execute {
                    params: Box::new(params.clone()),
                    response,
                },
                receiver,
            ));
        }
        if let Some((command, receiver)) = command {
            let index = start % self.slots.len();
            timeout(
                self.dispatch_timeout,
                self.slots[index].sender.send(command),
            )
            .await
            .map_err(|_| {
                JsonRpcError::new(
                    EXECUTOR_UNAVAILABLE,
                    "executor dispatch timed out",
                    Some(self.interpreter.clone()),
                )
            })?
            .map_err(|_| {
                JsonRpcError::new(EXECUTOR_UNAVAILABLE, "executor is unavailable", None)
            })?;
            selected = Some(receiver);
        }
        selected
            .ok_or_else(|| JsonRpcError::new(EXECUTOR_UNAVAILABLE, "no ready executor", None))?
            .await
            .map_err(|_| JsonRpcError::new(EXECUTOR_CRASHED, "executor dropped the task", None))?
    }

    async fn shutdown(&self) {
        for slot in &self.slots {
            let (sender, receiver) = oneshot::channel();
            if slot
                .sender
                .send(PoolCommand::Shutdown(sender))
                .await
                .is_ok()
            {
                let _ = timeout(self.dispatch_timeout, receiver).await;
            }
        }
    }
}

pub struct ExecutorPools {
    pools: BTreeMap<String, Arc<ExecutorPool>>,
}

impl ExecutorPools {
    pub async fn start(config: Arc<AllConfigs>) -> Result<Self, String> {
        for (name, profile) in &config.interpreters {
            let executable = profile.executable_path();
            if !profile.home.exists() || !executable.exists() {
                return Err(format!(
                    "interpreter {name} is incomplete: home={} executable={}",
                    profile.home.display(),
                    executable.display()
                ));
            }
            let executor = profile.executor_path(&config.executor_path);
            if !executor.exists() {
                return Err(format!(
                    "interpreter {name} executor binary does not exist: {}",
                    executor.display()
                ));
            }
        }
        let mut pools = BTreeMap::new();
        for (name, profile) in &config.interpreters {
            let pool = ExecutorPool::start(config.clone(), name.clone(), profile.clone()).await?;
            pools.insert(name.clone(), Arc::new(pool));
        }
        Ok(Self { pools })
    }

    pub async fn execute(&self, params: TaskExecuteParams) -> ExecutionResult {
        let pool = self.pools.get(&params.interpreter).ok_or_else(|| {
            JsonRpcError::new(
                EXECUTOR_UNAVAILABLE,
                "requested interpreter is not configured",
                Some(params.interpreter.clone()),
            )
        })?;
        pool.execute(params).await
    }

    pub fn capabilities(&self) -> Vec<InterpreterCapability> {
        self.pools.values().map(|pool| pool.capability()).collect()
    }

    pub fn capacity(&self) -> u16 {
        self.pools
            .values()
            .map(|pool| pool.healthy_capacity())
            .sum()
    }

    pub fn active(&self) -> u16 {
        self.pools
            .values()
            .map(|pool| pool.active.load(Ordering::Relaxed))
            .sum()
    }

    pub fn processes(&self) -> Vec<ExecutorProcessInfo> {
        self.pools
            .values()
            .flat_map(|pool| pool.processes())
            .collect()
    }

    pub async fn shutdown(&self) {
        for pool in self.pools.values() {
            pool.shutdown().await;
        }
    }
}

struct ExecutorActor {
    config: Arc<AllConfigs>,
    interpreter: String,
    profile: InterpreterConfig,
    generation: u64,
    receiver: mpsc::Receiver<PoolCommand>,
    healthy: Arc<AtomicBool>,
    ready: Option<oneshot::Sender<Result<ExecutorReadyParams, String>>>,
    info: Arc<Mutex<ExecutorProcessInfo>>,
}

impl ExecutorActor {
    fn update_info(&self, update: impl FnOnce(&mut ExecutorProcessInfo)) {
        update(&mut self.info.lock().unwrap());
    }

    fn mark_ready(&self, process: &platform::RunningExecutor) {
        let ready = process.ready.clone();
        self.update_info(|info| {
            info.generation = self.generation;
            info.healthy = true;
            info.state = "ready".to_owned();
            info.pid = process.child.id();
            info.endpoint = process.endpoint();
            info.python_version = ready.python_version;
            info.executable = ready.executable;
            info.prefix = ready.prefix;
            info.current_run_id = None;
        });
    }

    fn mark_restarting(&self) {
        self.update_info(|info| {
            info.healthy = false;
            info.state = "restarting".to_owned();
            info.pid = None;
            info.current_run_id = None;
        });
    }

    async fn run(mut self) {
        let mut running = match platform::spawn(
            &self.config,
            &self.interpreter,
            &self.profile,
            self.generation,
        )
        .await
        {
            Ok(running) => {
                let ready = running.ready.clone();
                self.mark_ready(&running);
                self.healthy.store(true, Ordering::Relaxed);
                if let Some(sender) = self.ready.take() {
                    let _ = sender.send(Ok(ready));
                }
                Some(running)
            }
            Err(error) => {
                if let Some(sender) = self.ready.take() {
                    let _ = sender.send(Err(error));
                }
                return;
            }
        };
        let mut completed = 0_u64;
        loop {
            if running.is_none() {
                self.mark_restarting();
                sleep(Duration::from_millis(
                    self.config.executor_restart_backoff_ms,
                ))
                .await;
                self.generation += 1;
                match platform::spawn(
                    &self.config,
                    &self.interpreter,
                    &self.profile,
                    self.generation,
                )
                .await
                {
                    Ok(process) => {
                        self.mark_ready(&process);
                        running = Some(process);
                        self.healthy.store(true, Ordering::Relaxed);
                    }
                    Err(error) => {
                        log::error!(
                            "Unable to restart interpreter {} executor: {}",
                            self.interpreter,
                            error
                        );
                    }
                }
                continue;
            }
            if let Some(process) = &mut running {
                match process.child.try_wait() {
                    Ok(Some(status)) => {
                        log::error!(
                            "Interpreter {} executor exited unexpectedly: {status}",
                            self.interpreter
                        );
                        self.healthy.store(false, Ordering::Relaxed);
                        self.mark_restarting();
                        running = None;
                        continue;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        log::error!("Unable to inspect executor process: {error}");
                        self.healthy.store(false, Ordering::Relaxed);
                        self.mark_restarting();
                        running = None;
                        continue;
                    }
                }
            }
            let command = tokio::select! {
                command = self.receiver.recv() => command,
                _ = sleep(Duration::from_millis(250)) => continue,
            };
            let Some(command) = command else {
                break;
            };
            match command {
                PoolCommand::Execute {
                    mut params,
                    response,
                } => {
                    params.executor_generation = Some(self.generation);
                    self.update_info(|info| {
                        info.state = "busy".to_owned();
                        info.current_run_id = Some(params.run_id.clone());
                    });
                    let process = running.as_mut().unwrap();
                    let result =
                        execute_on_process(process, &params, self.config.max_frame_bytes).await;
                    self.update_info(|info| {
                        info.current_run_id = None;
                        info.state = if result.is_err() {
                            "restarting".to_owned()
                        } else {
                            "ready".to_owned()
                        };
                    });
                    if result.is_err() {
                        self.healthy.store(false, Ordering::Relaxed);
                        self.mark_restarting();
                        if let Some(mut process) = running.take() {
                            process
                                .terminate(self.config.executor_shutdown_timeout_ms)
                                .await;
                        }
                    } else {
                        completed += 1;
                        if self.config.max_tasks_per_executor > 0
                            && completed >= self.config.max_tasks_per_executor
                        {
                            self.healthy.store(false, Ordering::Relaxed);
                            self.mark_restarting();
                            if let Some(mut process) = running.take() {
                                process
                                    .terminate(self.config.executor_shutdown_timeout_ms)
                                    .await;
                            }
                            completed = 0;
                        }
                    }
                    let _ = response.send(result);
                }
                PoolCommand::Shutdown(response) => {
                    if let Some(mut process) = running.take() {
                        let request = JsonRpcRequest::new(
                            format!("shutdown-{}", self.generation),
                            METHOD_EXECUTOR_SHUTDOWN,
                            &serde_json::json!({}),
                        );
                        if let Ok(request) = request {
                            let _ = write_json_frame(&mut process.stream, &request).await;
                            let _ = timeout(
                                Duration::from_millis(self.config.executor_shutdown_timeout_ms),
                                read_json_frame::<_, JsonRpcResponse>(
                                    &mut process.stream,
                                    self.config.max_frame_bytes,
                                ),
                            )
                            .await;
                        }
                        process
                            .terminate(self.config.executor_shutdown_timeout_ms)
                            .await;
                    }
                    self.update_info(|info| {
                        info.healthy = false;
                        info.state = "stopped".to_owned();
                        info.pid = None;
                        info.current_run_id = None;
                    });
                    self.healthy.store(false, Ordering::Relaxed);
                    let _ = response.send(());
                    return;
                }
            }
        }
        self.healthy.store(false, Ordering::Relaxed);
        if let Some(mut process) = running {
            process
                .terminate(self.config.executor_shutdown_timeout_ms)
                .await;
        }
    }
}

async fn execute_on_process(
    process: &mut platform::RunningExecutor,
    params: &TaskExecuteParams,
    max_frame_bytes: usize,
) -> ExecutionResult {
    let request = JsonRpcRequest::new(params.run_id.clone(), METHOD_TASK_EXECUTE, params)
        .map_err(JsonRpcError::internal)?;
    let duration = Duration::from_millis(params.execution_timeout_ms);
    let response = timeout(duration, async {
        write_json_frame(&mut process.stream, &request)
            .await
            .map_err(JsonRpcError::internal)?;
        read_json_frame::<_, JsonRpcResponse>(&mut process.stream, max_frame_bytes)
            .await
            .map_err(JsonRpcError::internal)
    })
    .await
    .map_err(|_| JsonRpcError::new(EXECUTION_TIMEOUT, "task execution timed out", None))??;
    response.validate()?;
    if response.id.as_ref() != Some(&JsonRpcId::String(params.run_id.clone())) {
        return Err(JsonRpcError::new(
            INVALID_RESPONSE,
            "response ID mismatch",
            None,
        ));
    }
    let result = response.decode_result::<TaskResultData>()?;
    if result.run_id != params.run_id
        || result.dispatch_id != params.dispatch_id
        || result.node_id != params.node_id
        || result.executor_generation != params.executor_generation.unwrap_or_default()
    {
        return Err(JsonRpcError::new(
            INVALID_RESPONSE,
            "executor response metadata mismatch",
            None,
        ));
    }
    Ok(result)
}

async fn read_ready<S>(
    stream: &mut S,
    config: &AllConfigs,
    interpreter: &str,
    profile: &InterpreterConfig,
    generation: u64,
) -> Result<ExecutorReadyParams, String>
where
    S: AsyncRead + Unpin,
{
    let request = timeout(
        Duration::from_millis(config.executor_startup_timeout_ms),
        read_json_frame::<_, JsonRpcRequest>(stream, config.max_frame_bytes),
    )
    .await
    .map_err(|_| "executor ready handshake timed out".to_owned())?
    .map_err(|error| error.to_string())?;
    if request.method != METHOD_EXECUTOR_READY {
        return Err(format!("expected executor.ready, got {}", request.method));
    }
    let ready: ExecutorReadyParams = request.params().map_err(|error| error.to_string())?;
    if ready.generation != generation || ready.interpreter != interpreter {
        return Err("executor ready metadata mismatch".to_owned());
    }
    if let Some(expected) = expected_python_minor(&profile.home)
        && !ready
            .python_version
            .strip_prefix(&expected)
            .is_some_and(|suffix| suffix.starts_with('.'))
    {
        return Err(format!(
            "interpreter {interpreter} ABI mismatch: venv requires {expected}, Executor reports {}",
            ready.python_version
        ));
    }
    Ok(ready)
}

fn expected_python_minor(home: &std::path::Path) -> Option<String> {
    let config = std::fs::read_to_string(home.join("pyvenv.cfg")).ok()?;
    for line in config.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if matches!(key.trim(), "version" | "version_info") {
            let mut parts = value.trim().split('.');
            let major = parts.next()?;
            let minor = parts.next()?;
            return Some(format!("{major}.{minor}"));
        }
    }
    None
}

fn spawn_log_tasks(child: &mut Child, label: String) {
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(log_stream(stdout, format!("{label} stdout")));
    }
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(log_stream(stderr, format!("{label} stderr")));
    }
}

async fn log_stream<R>(reader: R, label: String)
where
    R: AsyncRead + Unpin,
{
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = if line.len() > 16_384 {
            let truncated = line.chars().take(16_384).collect::<String>();
            format!("{truncated}…")
        } else {
            line
        };
        log::info!("{label}: {line}");
    }
}

fn command_environment(command: &mut tokio::process::Command, profile: &InterpreterConfig) {
    let absolute = |path: &std::path::Path| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| std::path::PathBuf::from("."))
                .join(path)
        }
    };
    let home = absolute(&profile.home);
    let executable = if profile.executable.is_some() {
        absolute(&profile.executable_path())
    } else if cfg!(windows) {
        home.join("Scripts").join("python.exe")
    } else {
        home.join("bin").join("python")
    };
    let path_dir = if cfg!(windows) {
        home.join("Scripts")
    } else {
        home.join("bin")
    };
    let mut paths = vec![path_dir];
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path));
    }
    command
        .env("PYTHONEXECUTABLE", executable)
        .env("VIRTUAL_ENV", home)
        .env("PYTHONNOUSERSITE", "1")
        .env_remove("PYTHONHOME");
    if let Ok(path) = std::env::join_paths(paths) {
        command.env("PATH", path);
    }
}
