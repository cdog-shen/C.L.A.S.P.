#![cfg(feature = "jc")]

use serde_json::{Value, json};
use share_lib::jc_protocol::*;
use tokio::io::AsyncWriteExt;

#[test]
fn request_response_and_notification_round_trip() {
    let request = JsonRpcRequest::new(
        "run-1",
        METHOD_TASK_EXECUTE,
        &json!({"script": "test_print"}),
    )
    .unwrap();
    assert!(request.id.is_some());
    assert_eq!(request.jsonrpc, JSONRPC_VERSION);

    let notification =
        JsonRpcRequest::notification(METHOD_NODE_HEARTBEAT, &json!({"active": 1})).unwrap();
    assert!(notification.id.is_none());

    let response = JsonRpcResponse::success("run-1", &json!({"code": 200})).unwrap();
    let encoded = serde_json::to_vec(&response).unwrap();
    let decoded: JsonRpcResponse = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(
        decoded.decode_result::<Value>().unwrap(),
        json!({"code": 200})
    );
}

#[test]
fn errors_and_invalid_responses_are_explicit() {
    let error = JsonRpcError::with_data(
        EXECUTION_TIMEOUT,
        "execution timeout",
        json!({"kind": "timeout"}),
    );
    let response = JsonRpcResponse::error(Some("run-1".into()), error.clone());
    assert_eq!(response.decode_result::<Value>().unwrap_err(), error);

    let invalid = JsonRpcResponse {
        jsonrpc: JSONRPC_VERSION.to_owned(),
        id: Some("run-1".into()),
        result: Some(json!({})),
        error: Some(error),
    };
    assert_eq!(invalid.validate().unwrap_err().code, INVALID_RESPONSE);
}

#[tokio::test]
async fn frames_support_fragmented_reads() {
    let (mut writer, mut reader) = tokio::io::duplex(128);
    let request = JsonRpcRequest::notification(METHOD_EXECUTOR_PING, &json!({})).unwrap();
    let body = serde_json::to_vec(&request).unwrap();
    let size = u32::try_from(body.len()).unwrap();

    let write = tokio::spawn(async move {
        writer.write_all(&size.to_be_bytes()[..2]).await.unwrap();
        writer.write_all(&size.to_be_bytes()[2..]).await.unwrap();
        for chunk in body.chunks(3) {
            writer.write_all(chunk).await.unwrap();
        }
    });
    let decoded: JsonRpcRequest = read_json_frame(&mut reader, 4096).await.unwrap();
    write.await.unwrap();
    assert_eq!(decoded, request);
}

#[tokio::test]
async fn frames_reject_oversized_payload_before_allocation() {
    let (mut writer, mut reader) = tokio::io::duplex(32);
    writer.write_all(&1024_u32.to_be_bytes()).await.unwrap();
    let error = read_json_frame::<_, Value>(&mut reader, 64)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        FrameError::TooLarge {
            size: 1024,
            max: 64
        }
    ));
}
