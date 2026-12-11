use std::sync::Arc;

use futures::StreamExt;
use lapin::{Consumer, options::*};
use share_lib::{data_structure::MailManErr, infrastructure::mq_client, jc_protocol::*};

use crate::{
    config::server,
    service::{
        completion::CompletionRegistry, dispatch::DbPool, node_registry::NodeRegistry, report,
    },
};

pub async fn run(
    db: DbPool,
    mq: Arc<lapin::Connection>,
    registry: Arc<NodeRegistry>,
    completion: Arc<CompletionRegistry>,
) {
    let channel = mq.create_channel().await.expect("report MQ channel failed");
    let prefix = server::GLOBAL_CONFIG
        .read()
        .unwrap()
        .mq_queue_prefix
        .clone();
    let exchange = format!("{prefix}.report");
    mq_client::declare_direct_exchange(&channel, &exchange)
        .await
        .expect("report exchange declaration failed");
    for (queue, routing_key) in [
        (format!("{prefix}.task_reports"), "task"),
        (format!("{prefix}.node_events"), "node"),
    ] {
        mq_client::declare_quorum_queue(&channel, &queue)
            .await
            .expect("report queue declaration failed");
        mq_client::bind_queue(&channel, &queue, &exchange, routing_key)
            .await
            .expect("report queue binding failed");
    }
    let task_consumer = channel
        .basic_consume(
            format!("{prefix}.task_reports").into(),
            "commander-task-reports".into(),
            BasicConsumeOptions::default(),
            lapin::types::FieldTable::default(),
        )
        .await
        .expect("task report consumer failed");
    let node_consumer = channel
        .basic_consume(
            format!("{prefix}.node_events").into(),
            "commander-node-events".into(),
            BasicConsumeOptions::default(),
            lapin::types::FieldTable::default(),
        )
        .await
        .expect("node event consumer failed");
    tokio::select! {
        _ = consume_tasks(task_consumer, db.clone(), completion) => {}
        _ = consume_nodes(node_consumer, db, registry) => {}
    }
}

async fn consume_tasks(mut consumer: Consumer, db: DbPool, completion: Arc<CompletionRegistry>) {
    while let Some(delivery) = consumer.next().await {
        let Ok(delivery) = delivery else {
            continue;
        };
        let result = match serde_json::from_slice::<JsonRpcMessage>(&delivery.data) {
            Ok(JsonRpcMessage::Request(request)) if request.method == METHOD_TASK_STARTED => {
                request
                    .params::<TaskStartedParams>()
                    .map_err(|error| {
                        MailManErr::new(400, "Service: Task Started", Some(error.to_string()), 1)
                    })
                    .and_then(|params| report::apply_started(params, &db))
            }
            Ok(JsonRpcMessage::Response(response)) => {
                report::apply_final(response, &db, &completion)
            }
            Ok(_) => Ok(()),
            Err(error) => {
                log::error!("Invalid task report JSON-RPC: {error}");
                Ok(())
            }
        };
        finish_delivery(delivery, result).await;
    }
}

async fn consume_nodes(mut consumer: Consumer, db: DbPool, registry: Arc<NodeRegistry>) {
    while let Some(delivery) = consumer.next().await {
        let Ok(delivery) = delivery else {
            continue;
        };
        let result = match serde_json::from_slice::<JsonRpcMessage>(&delivery.data) {
            Ok(JsonRpcMessage::Request(request))
                if matches!(
                    request.method.as_str(),
                    METHOD_NODE_REGISTER | METHOD_NODE_HEARTBEAT | METHOD_NODE_DRAINING
                ) =>
            {
                request
                    .params::<NodeEventParams>()
                    .map_err(|error| {
                        MailManErr::new(400, "Service: Node Report", Some(error.to_string()), 1)
                    })
                    .and_then(|params| report::apply_node_event(params, &db, &registry))
            }
            Ok(_) => Ok(()),
            Err(error) => {
                log::error!("Invalid node report JSON-RPC: {error}");
                Ok(())
            }
        };
        finish_delivery(delivery, result).await;
    }
}

async fn finish_delivery(
    delivery: lapin::message::Delivery,
    result: Result<(), MailManErr<'static, String>>,
) {
    match result {
        Ok(()) => {
            if let Err(error) = delivery.ack(BasicAckOptions::default()).await {
                log::error!("Report ack failed: {error}");
            }
        }
        Err(error) if error.code >= 400 && error.code < 500 => {
            log::error!("Dropping invalid report: {:?}", error.msg);
            let _ = delivery.ack(BasicAckOptions::default()).await;
        }
        Err(error) => {
            log::error!("Report processing failed; requeueing: {:?}", error.msg);
            if let Err(error) = delivery
                .nack(BasicNackOptions {
                    requeue: true,
                    ..Default::default()
                })
                .await
            {
                log::error!("Report nack failed: {error}");
            }
        }
    }
}
