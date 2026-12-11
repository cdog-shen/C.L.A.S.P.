use std::sync::Arc;

use actix_web::{HttpResponse, web};
use share_lib::err_mapping::MailManErrResponser;

use crate::service::{
    completion::CompletionRegistry,
    dispatch::DbPool,
    node_registry::{DispatchRequest, NodeRegistry},
    script_caller,
};

pub async fn call_sync(
    request: web::Json<DispatchRequest>,
    db_pool: web::Data<DbPool>,
    mq_pool: web::Data<Arc<lapin::Connection>>,
    registry: web::Data<Arc<NodeRegistry>>,
    completion: web::Data<Arc<CompletionRegistry>>,
) -> Result<HttpResponse, MailManErrResponser> {
    script_caller::call_sync(
        request.into_inner(),
        db_pool.get_ref(),
        mq_pool.get_ref(),
        registry.get_ref(),
        completion.get_ref(),
    )
    .await
}

pub async fn call_async(
    request: web::Json<DispatchRequest>,
    db_pool: web::Data<DbPool>,
    mq_pool: web::Data<Arc<lapin::Connection>>,
    registry: web::Data<Arc<NodeRegistry>>,
) -> Result<HttpResponse, MailManErrResponser> {
    script_caller::call_async(
        request.into_inner(),
        db_pool.get_ref(),
        mq_pool.get_ref(),
        registry.get_ref(),
    )
    .await
}
