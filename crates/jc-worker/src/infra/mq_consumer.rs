use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};

use chrono::Local;
use futures::StreamExt;
use lapin::{Channel, Consumer, options::*};
use once_cell::sync::Lazy;
use share_lib::{infrastructure::mq_client, jc_protocol::*};
use tokio::sync::Semaphore;

use crate::{
    config::worker::AllConfigs,
    infra::{executor::ExecutorPools, report::ReportPublisher},
    service::task,
};

pub struct QueueStats {
    sync: AtomicU16,
    r#async: AtomicU16,
}

pub static QUEUE_STATS: Lazy<QueueStats> = Lazy::new(|| QueueStats {
    sync: AtomicU16::new(0),
    r#async: AtomicU16::new(0),
});

impl QueueStats {
    pub fn get(&self, exec_type: &str) -> u16 {
        match exec_type {
            "sync" => self.sync.load(Ordering::Relaxed),
            _ => self.r#async.load(Ordering::Relaxed),
        }
    }

    fn start(&self, exec_type: &str) {
        match exec_type {
            "sync" => self.sync.fetch_add(1, Ordering::Relaxed),
            _ => self.r#async.fetch_add(1, Ordering::Relaxed),
        };
    }

    fn finish(&self, exec_type: &str) {
        match exec_type {
            "sync" => self.sync.fetch_sub(1, Ordering::Relaxed),
            _ => self.r#async.fetch_sub(1, Ordering::Relaxed),
        };
    }
}

pub struct QueueGuard(String);

impl QueueGuard {
    pub fn new(exec_type: &str) -> Self {
        let exec_type = exec_type.to_owned();
        QUEUE_STATS.start(&exec_type);
        Self(exec_type)
    }
}

impl Drop for QueueGuard {
    fn drop(&mut self) {
        QUEUE_STATS.finish(&self.0);
    }
}

pub async fn run(config: Arc<AllConfigs>, pools: Arc<ExecutorPools>) {
    let conn = mq_client::connect(&config.mq_str)
        .await
        .expect("MQ connection failed");
    let channel = conn.create_channel().await.expect("MQ channel failed");
    let report_channel = conn
        .create_channel()
        .await
        .expect("MQ report channel failed");
    let reports = Arc::new(ReportPublisher::new(
        report_channel,
        &config.mq_queue_prefix,
    ));
    declare_topology(&channel, &config).await;
    reports
        .node(METHOD_NODE_REGISTER, &node_event(&config, &pools, "ready"))
        .await
        .expect("node registration failed");
    let sync_queue = node_queue(&config, "sync");
    let async_queue = node_queue(&config, "async");
    let sync_consumer = consumer(&channel, &sync_queue, "sync").await;
    let async_consumer = consumer(&channel, &async_queue, "async").await;
    let prefetch = pools.capacity().max(1);
    channel
        .basic_qos(prefetch, BasicQosOptions { global: true })
        .await
        .expect("MQ qos failed");
    let heartbeat = {
        let config = config.clone();
        let pools = pools.clone();
        let reports = reports.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(
                config.heartbeat_interval_ms,
            ));
            loop {
                interval.tick().await;
                if let Err(error) = reports
                    .node(METHOD_NODE_HEARTBEAT, &node_event(&config, &pools, "ready"))
                    .await
                {
                    log::error!("Node heartbeat failed: {:?}", error.msg);
                }
            }
        })
    };
    let semaphore = Arc::new(Semaphore::new(prefetch as usize));
    tokio::select! {
        _ = consume_loop(sync_consumer, config.clone(), pools.clone(), reports.clone(), semaphore.clone()) => {}
        _ = consume_loop(async_consumer, config.clone(), pools.clone(), reports.clone(), semaphore) => {}
        _ = tokio::signal::ctrl_c() => {
            log::info!("Worker shutdown requested");
        }
    }
    heartbeat.abort();
    let _ = reports
        .node(
            METHOD_NODE_DRAINING,
            &node_event(&config, &pools, "draining"),
        )
        .await;
    pools.shutdown().await;
}

async fn declare_topology(channel: &Channel, config: &AllConfigs) {
    let prefix = &config.mq_queue_prefix;
    let dispatch = format!("{prefix}.dispatch");
    let report = format!("{prefix}.report");
    mq_client::declare_direct_exchange(channel, &dispatch)
        .await
        .expect("dispatch exchange declaration failed");
    mq_client::declare_direct_exchange(channel, &report)
        .await
        .expect("report exchange declaration failed");
    for exec_type in ["sync", "async"] {
        let queue = node_queue(config, exec_type);
        mq_client::declare_quorum_queue(channel, &queue)
            .await
            .expect("node queue declaration failed");
        mq_client::bind_queue(
            channel,
            &queue,
            &dispatch,
            &format!("{}.{}", config.node_id, exec_type),
        )
        .await
        .expect("node queue binding failed");
    }
    for (queue, routing_key) in [
        (format!("{prefix}.task_reports"), "task"),
        (format!("{prefix}.node_events"), "node"),
    ] {
        mq_client::declare_quorum_queue(channel, &queue)
            .await
            .expect("report queue declaration failed");
        mq_client::bind_queue(channel, &queue, &report, routing_key)
            .await
            .expect("report queue binding failed");
    }
}

async fn consumer(channel: &Channel, queue: &str, tag: &str) -> Consumer {
    channel
        .basic_consume(
            queue.into(),
            tag.into(),
            BasicConsumeOptions::default(),
            lapin::types::FieldTable::default(),
        )
        .await
        .expect("MQ consumer declaration failed")
}

fn node_queue(config: &AllConfigs, exec_type: &str) -> String {
    format!(
        "{}.node.{}.{}",
        config.mq_queue_prefix, config.node_id, exec_type
    )
}

fn node_event(config: &AllConfigs, pools: &ExecutorPools, state: &str) -> NodeEventParams {
    let hostname = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| config.node_id.clone());
    NodeEventParams {
        node_id: config.node_id.clone(),
        hostname,
        platform: TargetPlatform::current(),
        tags: config.tags.iter().cloned().collect(),
        interpreters: pools.capabilities(),
        capacity: pools.capacity(),
        active: pools.active(),
        generation: 1,
        state: state.to_owned(),
        reported_at: Local::now().to_rfc3339(),
        management_url: config.management_url.clone(),
    }
}

async fn consume_loop(
    mut consumer: Consumer,
    config: Arc<AllConfigs>,
    pools: Arc<ExecutorPools>,
    reports: Arc<ReportPublisher>,
    semaphore: Arc<Semaphore>,
) {
    while let Some(delivery) = consumer.next().await {
        let delivery = match delivery {
            Ok(delivery) => delivery,
            Err(error) => {
                log::error!("MQ delivery error: {error}");
                continue;
            }
        };
        let permit = match semaphore.clone().acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => return,
        };
        let config = config.clone();
        let pools = pools.clone();
        let reports = reports.clone();
        tokio::spawn(async move {
            let _permit = permit;
            match task::execute(&delivery.data, &config, &pools, &reports).await {
                Ok(()) => {
                    if let Err(error) = delivery.ack(BasicAckOptions::default()).await {
                        log::error!("Task ack failed: {error}");
                    }
                }
                Err(error) => {
                    log::error!("Task processing failed: {:?}", error.msg);
                }
            }
        });
    }
}
