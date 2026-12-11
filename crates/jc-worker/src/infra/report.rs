use std::time::Duration;

use lapin::Channel;
use serde::Serialize;
use share_lib::{data_structure::MailManErr, infrastructure::mq_client, jc_protocol::*};

#[derive(Clone)]
pub struct ReportPublisher {
    channel: Channel,
    exchange: String,
}

impl ReportPublisher {
    pub fn new(channel: Channel, prefix: &str) -> Self {
        Self {
            channel,
            exchange: format!("{prefix}.report"),
        }
    }

    pub async fn started(
        &self,
        params: &TaskStartedParams,
    ) -> Result<(), MailManErr<'static, String>> {
        let request =
            JsonRpcRequest::notification(METHOD_TASK_STARTED, params).map_err(|error| {
                MailManErr::new(
                    500,
                    "Infrastructure: task report",
                    Some(error.to_string()),
                    1,
                )
            })?;
        self.publish_with_retry("task", &request).await
    }

    pub async fn finished(
        &self,
        response: &JsonRpcResponse,
    ) -> Result<(), MailManErr<'static, String>> {
        self.publish_with_retry("task", response).await
    }

    pub async fn node(
        &self,
        method: &str,
        params: &NodeEventParams,
    ) -> Result<(), MailManErr<'static, String>> {
        let request = JsonRpcRequest::notification(method, params).map_err(|error| {
            MailManErr::new(
                500,
                "Infrastructure: node report",
                Some(error.to_string()),
                1,
            )
        })?;
        self.publish_with_retry("node", &request).await
    }

    async fn publish_with_retry<T: Serialize + ?Sized>(
        &self,
        routing_key: &str,
        payload: &T,
    ) -> Result<(), MailManErr<'static, String>> {
        let mut backoff = Duration::from_millis(100);
        loop {
            match mq_client::publish_json_confirm(
                &self.channel,
                &self.exchange,
                routing_key,
                payload,
            )
            .await
            {
                Ok(()) => return Ok(()),
                Err(error) => {
                    log::error!("Unable to publish JC report: {:?}", error.msg);
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(5));
                }
            }
        }
    }
}
