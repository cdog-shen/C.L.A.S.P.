use std::sync::Arc;

use jc_worker::{
    config::worker::GLOBAL_CONFIG,
    infra::{executor::ExecutorPools, manage_server, mq_consumer},
};
use share_lib::logger;

#[tokio::main]
async fn main() {
    if let Err(error) = GLOBAL_CONFIG.write().unwrap().reload() {
        panic!("worker config load failed: {error:?}");
    }
    let config = Arc::new(GLOBAL_CONFIG.read().unwrap().clone());
    logger::init_logger(&config.log_path, &config.log_level);
    let pools = match ExecutorPools::start(config.clone()).await {
        Ok(pools) => Arc::new(pools),
        Err(error) => panic!("executor pool startup failed: {error}"),
    };
    let management = manage_server::start(config.clone(), pools.clone())
        .await
        .expect("management endpoint startup failed");
    tokio::spawn(management);
    mq_consumer::run(config, pools).await;
}
