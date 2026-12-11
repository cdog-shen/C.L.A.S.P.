use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::PathBuf,
    sync::{Mutex, RwLock},
};

use once_cell::sync::Lazy;
use share_lib::{
    cfg_reader::read_config, data_structure::MailManErr, jc_protocol::DEFAULT_MAX_FRAME_BYTES,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterpreterConfig {
    pub home: PathBuf,
    pub executable: Option<PathBuf>,
    pub executor_binary: Option<PathBuf>,
    pub requirements: Option<PathBuf>,
    pub pool_size: u16,
}

impl InterpreterConfig {
    pub fn executable_path(&self) -> PathBuf {
        if let Some(executable) = &self.executable {
            return executable.clone();
        }
        if cfg!(windows) {
            self.home.join("Scripts").join("python.exe")
        } else {
            self.home.join("bin").join("python")
        }
    }

    pub fn executor_path(&self, default: &str) -> PathBuf {
        self.executor_binary
            .clone()
            .unwrap_or_else(|| PathBuf::from(default))
    }
}

#[derive(Debug, Clone)]
pub struct AllConfigs {
    pub log_path: String,
    pub log_level: String,
    pub node_id: String,
    pub tags: BTreeSet<String>,
    pub script_dir: PathBuf,
    pub executor_path: String,
    pub executor_config: PathBuf,
    pub runtime_dir: PathBuf,
    pub max_frame_bytes: usize,
    pub executor_startup_timeout_ms: u64,
    pub executor_dispatch_timeout_ms: u64,
    pub executor_shutdown_timeout_ms: u64,
    pub executor_restart_backoff_ms: u64,
    pub max_tasks_per_executor: u64,
    pub heartbeat_interval_ms: u64,
    pub management_listen_addr: String,
    pub management_port: u16,
    pub management_url: String,
    pub master_addr: String,
    pub master_port: u16,
    pub register_name: String,
    pub mq_str: String,
    pub mq_queue_prefix: String,
    pub interpreters: BTreeMap<String, InterpreterConfig>,
}

impl AllConfigs {
    pub fn new() -> Self {
        Self {
            log_path: "log/worker.log".to_owned(),
            log_level: "INFO".to_owned(),
            node_id: String::new(),
            tags: BTreeSet::new(),
            script_dir: PathBuf::from("script"),
            executor_path: "./jc-executor".to_owned(),
            executor_config: PathBuf::from("job_center_executor.toml"),
            runtime_dir: PathBuf::from("runtime/jc"),
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            executor_startup_timeout_ms: 10_000,
            executor_dispatch_timeout_ms: 300_000,
            executor_shutdown_timeout_ms: 5_000,
            executor_restart_backoff_ms: 500,
            max_tasks_per_executor: 0,
            heartbeat_interval_ms: 5_000,
            management_listen_addr: "127.0.0.1".to_owned(),
            management_port: 9007,
            management_url: "http://127.0.0.1:9007".to_owned(),
            master_addr: "127.0.0.1".to_owned(),
            master_port: 8000,
            register_name: "jc-worker".to_owned(),
            mq_str: String::new(),
            mq_queue_prefix: "job_center".to_owned(),
            interpreters: BTreeMap::new(),
        }
    }

    pub fn reload(&mut self) -> Result<(), MailManErr<'static, String>> {
        let config = read_config(&mut CONFIG_FILE_HANDLE.lock().unwrap())?;
        let mut next = Self::new();
        let server = &config["server_config"];
        next.log_path = required_string(server, "log_path")?.to_owned();
        next.log_level = required_string(server, "log_level")?.to_owned();
        next.node_id = required_string(server, "node_id")?.to_owned();
        if next.node_id.trim().is_empty() {
            return Err(config_error("server_config:node_id must not be empty"));
        }
        next.tags = server["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect();
        if let Some(value) = server["script_dir"].as_str() {
            next.script_dir = PathBuf::from(value);
        }
        if let Some(value) = server["executor_path"].as_str() {
            next.executor_path = value.to_owned();
        }
        if let Some(value) = server["executor_config"].as_str() {
            next.executor_config = PathBuf::from(value);
        }
        if let Some(value) = server["runtime_dir"].as_str() {
            next.runtime_dir = PathBuf::from(value);
        }
        next.max_frame_bytes =
            optional_u64(server, "max_frame_bytes", next.max_frame_bytes as u64)?
                .try_into()
                .map_err(|_| config_error("server_config:max_frame_bytes is too large"))?;
        next.executor_startup_timeout_ms = optional_u64(
            server,
            "executor_startup_timeout_ms",
            next.executor_startup_timeout_ms,
        )?;
        next.executor_dispatch_timeout_ms = optional_u64(
            server,
            "executor_dispatch_timeout_ms",
            next.executor_dispatch_timeout_ms,
        )?;
        next.executor_shutdown_timeout_ms = optional_u64(
            server,
            "executor_shutdown_timeout_ms",
            next.executor_shutdown_timeout_ms,
        )?;
        next.executor_restart_backoff_ms = optional_u64(
            server,
            "executor_restart_backoff_ms",
            next.executor_restart_backoff_ms,
        )?;
        next.max_tasks_per_executor = optional_u64(
            server,
            "max_tasks_per_executor",
            next.max_tasks_per_executor,
        )?;
        next.heartbeat_interval_ms =
            optional_u64(server, "heartbeat_interval_ms", next.heartbeat_interval_ms)?;
        if let Some(value) = server["management_listen_addr"].as_str() {
            next.management_listen_addr = value.to_owned();
        }
        if let Some(value) = server["management_port"].as_u64()
            && let Ok(port) = u16::try_from(value)
        {
            next.management_port = port;
        }
        if let Some(value) = server["management_url"].as_str() {
            next.management_url = value.to_owned();
        }
        if let Some(value) = server["master_addr"].as_str() {
            next.master_addr = value.to_owned();
        }
        if let Some(value) = server["master_port"].as_u64()
            && let Ok(port) = u16::try_from(value)
        {
            next.master_port = port;
        }
        if let Some(value) = server["register_name"].as_str() {
            next.register_name = value.to_owned();
        }
        next.mq_str = required_string(&config["mq_config"], "mq_str")?.to_owned();
        if let Some(value) = config["mq_config"]["queue_prefix"].as_str() {
            next.mq_queue_prefix = value.to_owned();
        }
        next.interpreters = parse_interpreters(&config)?;
        *self = next;
        Ok(())
    }
}

impl Default for AllConfigs {
    fn default() -> Self {
        Self::new()
    }
}

fn required_string<'a>(
    config: &'a serde_json::Value,
    key: &str,
) -> Result<&'a str, MailManErr<'static, String>> {
    config
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| config_error(format!("missing string config {key}")))
}

fn optional_u64(
    config: &serde_json::Value,
    key: &str,
    default: u64,
) -> Result<u64, MailManErr<'static, String>> {
    match config.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| config_error(format!("{key} must be a positive integer"))),
    }
}

pub fn parse_interpreters(
    config: &serde_json::Map<String, serde_json::Value>,
) -> Result<BTreeMap<String, InterpreterConfig>, MailManErr<'static, String>> {
    let profiles = config
        .get("interpreters")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| config_error("[interpreters] must be a table"))?;
    if !profiles.contains_key("default") {
        return Err(config_error("[interpreters.default] is required"));
    }
    profiles
        .iter()
        .map(|(name, value)| {
            if name.is_empty()
                || !name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            {
                return Err(config_error(format!("invalid interpreter name: {name}")));
            }
            let profile = value
                .as_object()
                .ok_or_else(|| config_error(format!("interpreter {name} must be a table")))?;
            let home = required_string(value, "home")?;
            if home.is_empty() {
                return Err(config_error(format!("interpreter {name} home is empty")));
            }
            let pool_size = profile
                .get("pool_size")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
                .filter(|value| *value > 0)
                .ok_or_else(|| {
                    config_error(format!("interpreter {name} pool_size must be positive"))
                })?;
            Ok((
                name.clone(),
                InterpreterConfig {
                    home: PathBuf::from(home),
                    executable: profile
                        .get("executable")
                        .and_then(serde_json::Value::as_str)
                        .map(PathBuf::from),
                    executor_binary: profile
                        .get("executor_binary")
                        .and_then(serde_json::Value::as_str)
                        .map(PathBuf::from),
                    requirements: profile
                        .get("requirements")
                        .and_then(serde_json::Value::as_str)
                        .map(PathBuf::from),
                    pool_size,
                },
            ))
        })
        .collect()
}

fn config_error(message: impl Into<String>) -> MailManErr<'static, String> {
    MailManErr::new(500, "Config Missing", Some(message.into()), 1)
}

pub static CONFIG_FILE_HANDLE: Lazy<Mutex<File>> = Lazy::new(|| {
    let path = std::env::current_dir()
        .expect("Unable to get workspace path")
        .join("job_center_worker.toml");
    let file = File::open(&path).expect("Unable to open config file");
    Mutex::new(file)
});

pub static GLOBAL_CONFIG: Lazy<RwLock<AllConfigs>> = Lazy::new(|| RwLock::new(AllConfigs::new()));
