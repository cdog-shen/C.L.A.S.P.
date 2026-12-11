use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use share_lib::jc_protocol::{InterpreterCapability, NodeEventParams, TargetPlatform};

use crate::model::worker_node::WorkerNodeModel;

fn default_interpreter() -> String {
    "default".to_owned()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct NodeSelector {
    pub platform: Option<TargetPlatform>,
    pub tags_all: BTreeSet<String>,
    pub tags_any: BTreeSet<String>,
    pub node_ids: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DispatchMode {
    #[default]
    Single,
    Multiple,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DispatchPolicy {
    pub mode: DispatchMode,
    pub node_count: Option<usize>,
}

pub fn default_execution_timeout_ms() -> u64 {
    30_000
}

fn deserialize_execution_timeout_ms<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u64>::deserialize(deserializer)
        .map(|value| value.unwrap_or(default_execution_timeout_ms()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispatchRequest {
    pub script: String,
    pub params: Value,
    #[serde(default = "default_interpreter")]
    pub interpreter: String,
    #[serde(default)]
    pub selector: NodeSelector,
    #[serde(default)]
    pub dispatch: DispatchPolicy,
    #[serde(
        default = "default_execution_timeout_ms",
        deserialize_with = "deserialize_execution_timeout_ms"
    )]
    pub execution_timeout_ms: u64,
    #[serde(default)]
    pub wait_timeout_ms: Option<u64>,
    #[serde(default)]
    pub comment: String,
    #[serde(skip)]
    pub cron_id: Option<String>,
}

#[derive(Debug)]
pub struct NodeRegistry {
    nodes: RwLock<BTreeMap<String, WorkerNodeModel>>,
    heartbeat_ttl: chrono::Duration,
    round_robin: AtomicUsize,
}

impl NodeRegistry {
    pub fn new(nodes: Vec<WorkerNodeModel>, heartbeat_ttl_seconds: i64) -> Self {
        Self {
            nodes: RwLock::new(
                nodes
                    .into_iter()
                    .map(|node| (node.node_id.clone(), node))
                    .collect(),
            ),
            heartbeat_ttl: chrono::Duration::seconds(heartbeat_ttl_seconds),
            round_robin: AtomicUsize::new(0),
        }
    }

    pub fn apply_event(&self, event: NodeEventParams) -> WorkerNodeModel {
        let node = Self::model_from_event(event);
        self.apply_model(node.clone());
        node
    }

    pub fn apply_model(&self, node: WorkerNodeModel) {
        self.nodes
            .write()
            .unwrap()
            .insert(node.node_id.clone(), node);
    }

    pub fn model_from_event(event: NodeEventParams) -> WorkerNodeModel {
        let now = Local::now().naive_local();
        let platform = match event.platform {
            TargetPlatform::Unix => "unix",
            TargetPlatform::Nt => "nt",
        };
        WorkerNodeModel {
            node_id: event.node_id,
            hostname: event.hostname,
            platform: platform.to_owned(),
            tags: serde_json::to_value(event.tags).unwrap_or_else(|_| Value::Array(Vec::new())),
            interpreters: serde_json::to_value(event.interpreters)
                .unwrap_or_else(|_| Value::Array(Vec::new())),
            capacity: i32::from(event.capacity),
            active: i32::from(event.active),
            generation: event.generation as i64,
            state: event.state,
            last_heartbeat: now,
            update_time: now,
            management_url: event.management_url,
        }
    }

    pub fn list(&self) -> Vec<WorkerNodeModel> {
        self.nodes.read().unwrap().values().cloned().collect()
    }

    pub fn get(&self, node_id: &str) -> Option<WorkerNodeModel> {
        self.nodes.read().unwrap().get(node_id).cloned()
    }

    pub fn select(&self, request: &DispatchRequest) -> Result<Vec<WorkerNodeModel>, String> {
        self.validate(request)?;
        let now = Local::now().naive_local();
        let mut nodes = self
            .nodes
            .read()
            .unwrap()
            .values()
            .filter(|node| self.matches(node, request, now))
            .cloned()
            .collect::<Vec<_>>();
        nodes.sort_by(|left, right| {
            let left_available = left.capacity.saturating_sub(left.active);
            let right_available = right.capacity.saturating_sub(right.active);
            right_available
                .cmp(&left_available)
                .then_with(|| left.active.cmp(&right.active))
                .then_with(|| left.node_id.cmp(&right.node_id))
        });
        if nodes.is_empty() {
            return Err("no online worker node matches the request".to_owned());
        }
        let offset = self.round_robin.fetch_add(1, Ordering::Relaxed) % nodes.len();
        nodes.rotate_left(offset);
        match request.dispatch.mode {
            DispatchMode::Single => Ok(nodes.into_iter().take(1).collect()),
            DispatchMode::Multiple => {
                let count = request.dispatch.node_count.unwrap_or(nodes.len());
                if count > nodes.len() {
                    return Err(format!(
                        "requested {count} worker nodes but only {} match",
                        nodes.len()
                    ));
                }
                Ok(nodes.into_iter().take(count).collect())
            }
        }
    }

    fn validate(&self, request: &DispatchRequest) -> Result<(), String> {
        if request.script.is_empty() || !request.params.is_object() {
            return Err("script and object params are required".to_owned());
        }
        if request.execution_timeout_ms == 0 {
            return Err("execution_timeout_ms must be positive".to_owned());
        }
        match request.dispatch.mode {
            DispatchMode::Single if !matches!(request.dispatch.node_count, None | Some(1)) => {
                Err("single dispatch requires node_count to be absent or 1".to_owned())
            }
            DispatchMode::Multiple if request.dispatch.node_count == Some(0) => {
                Err("multiple dispatch node_count must be positive".to_owned())
            }
            _ => Ok(()),
        }
    }

    fn matches(
        &self,
        node: &WorkerNodeModel,
        request: &DispatchRequest,
        now: chrono::NaiveDateTime,
    ) -> bool {
        if node.state != "ready"
            || node.capacity <= node.active
            || now.signed_duration_since(node.last_heartbeat) > self.heartbeat_ttl
        {
            return false;
        }
        if let Some(platform) = request.selector.platform {
            let expected = match platform {
                TargetPlatform::Unix => "unix",
                TargetPlatform::Nt => "nt",
            };
            if node.platform != expected {
                return false;
            }
        }
        if !request.selector.node_ids.is_empty()
            && !request.selector.node_ids.contains(&node.node_id)
        {
            return false;
        }
        let tags = node
            .tags
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        if !request
            .selector
            .tags_all
            .iter()
            .all(|tag| tags.contains(tag.as_str()))
        {
            return false;
        }
        if !request.selector.tags_any.is_empty()
            && !request
                .selector
                .tags_any
                .iter()
                .any(|tag| tags.contains(tag.as_str()))
        {
            return false;
        }
        let interpreters =
            serde_json::from_value::<Vec<InterpreterCapability>>(node.interpreters.clone())
                .unwrap_or_default();
        interpreters.iter().any(|interpreter| {
            interpreter.name == request.interpreter && interpreter.capacity > interpreter.active
        })
    }
}
