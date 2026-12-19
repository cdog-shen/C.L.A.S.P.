use actix_web::web::{self};
use log::info;
use share_lib::{
    log_info,
    middleware::user_auth::{UserAuth, UserAuthConfig},
};

use crate::{api::*, config::server::GLOBAL_CONFIG};

fn user_auth() -> UserAuth {
    let config = GLOBAL_CONFIG.read().unwrap();
    UserAuth::new(UserAuthConfig {
        #[cfg(not(feature = "individual"))]
        master_addr: config.master_addr.clone(),
        #[cfg(not(feature = "individual"))]
        master_port: config.master_port,
        #[cfg(not(feature = "individual"))]
        subsys_name: config.register_name.clone(),
        subsys_uuid: config.subsys_uuid.clone(),
    })
}

// 路由表人工排版：一行一个 service/resource，rustfmt 跳过本函数以保持布局
#[rustfmt::skip]
pub fn config_services(cfg: &mut web::ServiceConfig) {
    log_info!("Configuring routes...");
    cfg.service(web::resource("/api/hey").route(web::post().to(hey_hi_hello::hey)));
    cfg.service(web::resource("/api/version").route(web::get().to(version::get)));

    #[cfg(not(feature = "individual"))]
    cfg.service(web::resource("/api/manage/refresh_master")
        .route(web::post().to(system_manage::refresh_master)));

    let api_scope = web::scope("/api")
        .service(web::scope("/log")
            .service(web::resource("/get").route(web::get().to(job_log::get_all)))
            // .service(web::resource("/new").route(web::post().to(job_log::new)))
            .service(web::resource("/delete").route(web::delete().to(job_log::delete))))
        .service(web::scope("/cron")
            .service(web::resource("/get").route(web::get().to(cron_job::get_all)))
            .service(web::resource("/new").route(web::post().to(cron_job::new)))
            .service(web::resource("/update").route(web::patch().to(cron_job::update)))
            .service(web::resource("/delete").route(web::delete().to(cron_job::delete)))
            .service(web::resource("/refresh").route(web::post().to(cron_job::refresh))))
        .service(web::scope("/script")
            .service(web::resource("/sync").route(web::post().to(script_caller::call_sync)))
            .service(web::resource("/async").route(web::post().to(script_caller::call_async))))
        .service(web::scope("/node")
            .service(web::resource("/list").route(web::get().to(node::list)))
            .service(web::resource("/inspect").route(web::get().to(node::inspect))));

    #[cfg(not(feature = "individual"))]
    let api_scope = api_scope
        // register_help 响应含 subsys_uuid，必须过 UserAuth 鉴权
        .service(web::resource("/manage/register_help").route(web::get().to(system_manage::register_help)));

    cfg.service(api_scope.wrap(user_auth()));
}

//         .service(
//             web::resource("/{id}")
//             .route(web::request_type().to(manage::fn)),
