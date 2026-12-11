use std::{io, time::Duration};

use tokio::net::UnixStream;

pub type ExecutorStream = UnixStream;

pub async fn connect(endpoint: &str) -> io::Result<ExecutorStream> {
    let mut last_error = None;
    for _ in 0..20 {
        match UnixStream::connect(endpoint).await {
            Ok(stream) => return Ok(stream),
            Err(error) => {
                last_error = Some(error);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    Err(last_error.unwrap_or_else(|| io::Error::other("unable to connect to worker")))
}
