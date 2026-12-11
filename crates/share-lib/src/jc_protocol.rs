use std::fmt;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub const JSONRPC_VERSION: &str = "2.0";
pub const DEFAULT_MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub const METHOD_TASK_EXECUTE: &str = "task.execute";
pub const METHOD_TASK_STARTED: &str = "task.started";
pub const METHOD_NODE_REGISTER: &str = "node.register";
pub const METHOD_NODE_HEARTBEAT: &str = "node.heartbeat";
pub const METHOD_NODE_DRAINING: &str = "node.draining";
pub const METHOD_EXECUTOR_READY: &str = "executor.ready";
pub const METHOD_EXECUTOR_PING: &str = "executor.ping";
pub const METHOD_EXECUTOR_SHUTDOWN: &str = "executor.shutdown";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const EXECUTOR_UNAVAILABLE: i64 = -32000;
pub const EXECUTION_TIMEOUT: i64 = -32001;
pub const GENERATION_MISMATCH: i64 = -32002;
pub const FRAME_TOO_LARGE: i64 = -32003;
pub const EXECUTOR_CRASHED: i64 = -32004;
pub const INVALID_RESPONSE: i64 = -32005;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    String(String),
    Number(i64),
}

impl From<String> for JsonRpcId {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for JsonRpcId {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<JsonRpcId>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    pub fn new<T: Serialize>(
        id: impl Into<JsonRpcId>,
        method: impl Into<String>,
        params: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(id.into()),
            method: method.into(),
            params: Some(serde_json::to_value(params)?),
        })
    }

    pub fn notification<T: Serialize>(
        method: impl Into<String>,
        params: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: None,
            method: method.into(),
            params: Some(serde_json::to_value(params)?),
        })
    }

    pub fn validate(&self) -> Result<(), JsonRpcError> {
        if self.jsonrpc != JSONRPC_VERSION || self.method.is_empty() {
            return Err(JsonRpcError::new(
                INVALID_REQUEST,
                "invalid JSON-RPC request",
                None,
            ));
        }
        Ok(())
    }

    pub fn params<T: DeserializeOwned>(&self) -> Result<T, JsonRpcError> {
        serde_json::from_value(self.params.clone().unwrap_or(Value::Null)).map_err(|error| {
            JsonRpcError::new(
                INVALID_PARAMS,
                "invalid JSON-RPC params",
                Some(error.to_string()),
            )
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<JsonRpcId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    pub fn success<T: Serialize>(
        id: impl Into<JsonRpcId>,
        result: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(id.into()),
            result: Some(serde_json::to_value(result)?),
            error: None,
        })
    }

    pub fn error(id: Option<JsonRpcId>, error: JsonRpcError) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }

    pub fn validate(&self) -> Result<(), JsonRpcError> {
        if self.jsonrpc != JSONRPC_VERSION || self.result.is_some() == self.error.is_some() {
            return Err(JsonRpcError::new(
                INVALID_RESPONSE,
                "invalid JSON-RPC response",
                None,
            ));
        }
        Ok(())
    }

    pub fn decode_result<T: DeserializeOwned>(&self) -> Result<T, JsonRpcError> {
        self.validate()?;
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        serde_json::from_value(self.result.clone().unwrap_or(Value::Null)).map_err(|error| {
            JsonRpcError::new(
                INVALID_RESPONSE,
                "invalid JSON-RPC result",
                Some(error.to_string()),
            )
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcError {
    pub fn new(code: i64, message: impl Into<String>, data: Option<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: data.map(Value::String),
        }
    }

    pub fn with_data(code: i64, message: impl Into<String>, data: Value) -> Self {
        Self {
            code,
            message: message.into(),
            data: Some(data),
        }
    }

    pub fn internal(error: impl fmt::Display) -> Self {
        Self::new(INTERNAL_ERROR, "internal error", Some(error.to_string()))
    }
}

impl fmt::Display for JsonRpcError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "JSON-RPC {}: {}", self.code, self.message)
    }
}

impl std::error::Error for JsonRpcError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum JsonRpcMessage {
    Request(JsonRpcRequest),
    Response(JsonRpcResponse),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TargetPlatform {
    Unix,
    Nt,
}

impl TargetPlatform {
    pub fn current() -> Self {
        if cfg!(windows) { Self::Nt } else { Self::Unix }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskExecuteParams {
    pub run_id: String,
    pub dispatch_id: String,
    pub commander: String,
    pub node_id: String,
    pub script: String,
    pub params: Value,
    pub interpreter: String,
    pub exec_type: String,
    pub execution_timeout_ms: u64,
    #[serde(default)]
    pub comment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor_generation: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Success,
    BusinessError,
    PythonException,
    ExecutorError,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskErrorDetail {
    pub kind: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traceback: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskResultData {
    pub run_id: String,
    pub dispatch_id: String,
    pub node_id: String,
    pub executor_generation: u64,
    pub outcome: RunOutcome,
    pub code: i64,
    pub msg: String,
    pub data: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<TaskErrorDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskStartedParams {
    pub run_id: String,
    pub dispatch_id: String,
    pub node_id: String,
    pub executor_generation: u64,
    pub interpreter: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InterpreterCapability {
    pub name: String,
    pub python_version: String,
    pub capacity: u16,
    pub active: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeEventParams {
    pub node_id: String,
    pub hostname: String,
    pub platform: TargetPlatform,
    pub tags: Vec<String>,
    pub interpreters: Vec<InterpreterCapability>,
    pub capacity: u16,
    pub active: u16,
    pub generation: u64,
    pub state: String,
    pub reported_at: String,
    pub management_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutorProcessInfo {
    pub interpreter: String,
    pub slot: u16,
    pub generation: u64,
    pub healthy: bool,
    pub state: String,
    pub pid: Option<u32>,
    pub endpoint: String,
    pub python_version: String,
    pub executable: String,
    pub prefix: String,
    pub current_run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InterpreterInspection {
    pub name: String,
    pub home: String,
    pub executable: String,
    pub executor_binary: String,
    pub requirements: Option<String>,
    pub pool_size: u16,
    pub capacity: u16,
    pub active: u16,
    pub python_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueueInspection {
    pub name: String,
    pub kind: String,
    pub routing_key: String,
    pub in_flight: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogInspection {
    pub name: String,
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkerInspection {
    pub node_id: String,
    pub hostname: String,
    pub platform: TargetPlatform,
    pub tags: Vec<String>,
    pub state: String,
    pub capacity: u16,
    pub active: u16,
    pub interpreters: Vec<InterpreterInspection>,
    pub processes: Vec<ExecutorProcessInfo>,
    pub queues: Vec<QueueInspection>,
    pub logs: Vec<LogInspection>,
    pub reported_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutorReadyParams {
    pub generation: u64,
    pub interpreter: String,
    pub python_version: String,
    pub executable: String,
    pub prefix: String,
    pub base_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutorPingResult {
    pub generation: u64,
    pub interpreter: String,
    pub completed_tasks: u64,
}

#[cfg(feature = "jc")]
#[derive(Debug)]
pub enum FrameError {
    Io(std::io::Error),
    Json(serde_json::Error),
    TooLarge { size: usize, max: usize },
}

#[cfg(feature = "jc")]
impl fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "IPC I/O error: {error}"),
            Self::Json(error) => write!(formatter, "IPC JSON error: {error}"),
            Self::TooLarge { size, max } => {
                write!(formatter, "IPC frame size {size} exceeds limit {max}")
            }
        }
    }
}

#[cfg(feature = "jc")]
impl std::error::Error for FrameError {}

#[cfg(feature = "jc")]
impl From<std::io::Error> for FrameError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

#[cfg(feature = "jc")]
impl From<serde_json::Error> for FrameError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

#[cfg(feature = "jc")]
pub async fn write_json_frame<S, T>(stream: &mut S, value: &T) -> Result<(), FrameError>
where
    S: tokio::io::AsyncWrite + Unpin,
    T: Serialize + ?Sized,
{
    use tokio::io::AsyncWriteExt;

    let body = serde_json::to_vec(value)?;
    let size = u32::try_from(body.len()).map_err(|_| FrameError::TooLarge {
        size: body.len(),
        max: u32::MAX as usize,
    })?;
    stream.write_all(&size.to_be_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(())
}

#[cfg(feature = "jc")]
pub async fn read_json_frame<S, T>(stream: &mut S, max: usize) -> Result<T, FrameError>
where
    S: tokio::io::AsyncRead + Unpin,
    T: DeserializeOwned,
{
    use tokio::io::AsyncReadExt;

    let mut header = [0_u8; 4];
    stream.read_exact(&mut header).await?;
    let size = u32::from_be_bytes(header) as usize;
    if size > max {
        return Err(FrameError::TooLarge { size, max });
    }
    let mut body = vec![0_u8; size];
    stream.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
