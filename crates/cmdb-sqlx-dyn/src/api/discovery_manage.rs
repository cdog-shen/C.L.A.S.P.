use actix_web::{HttpResponse, web};
use serde::Deserialize;
use sqlx::PgPool;

use share_lib::err_mapping::MailManErrResponser;

use crate::service::discovery_service;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveryListQuery {
    pub schema: Option<String>,
}

pub async fn list_tables(
    query: web::Query<DiscoveryListQuery>,
    pool: web::Data<PgPool>,
) -> Result<HttpResponse, MailManErrResponser> {
    match discovery_service::list_tables(query.schema.clone(), pool.get_ref()).await {
        Ok(data) => Ok(HttpResponse::Ok().json(data)),
        Err(err) => Err(MailManErrResponser::mapping_from_mme(err)),
    }
}

pub async fn get_table(
    path: web::Path<(String, String)>,
    pool: web::Data<PgPool>,
) -> Result<HttpResponse, MailManErrResponser> {
    let (schema_name, table_name) = path.into_inner();
    match discovery_service::get_table(schema_name, table_name, pool.get_ref()).await {
        Ok(data) => Ok(HttpResponse::Ok().json(data)),
        Err(err) => Err(MailManErrResponser::mapping_from_mme(err)),
    }
}
