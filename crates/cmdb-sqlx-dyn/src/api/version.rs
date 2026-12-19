use actix_web::HttpResponse;
use share_lib::data_structure::{MailManOk, ServiceVersion};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVICE_TYPE: &str = "cmdb-sqlx-dyn";
const MODE: &str = if cfg!(feature = "individual") {
    "individual"
} else {
    "normal"
};

/// 返回编译期服务版本、类型与运行模式。
pub async fn get() -> HttpResponse {
    HttpResponse::Ok().json(MailManOk::new(
        200,
        "Service: Version",
        Some(ServiceVersion::new(VERSION, SERVICE_TYPE, MODE)),
    ))
}
