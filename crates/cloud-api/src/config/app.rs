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
        .service(web::scope("/account_db")
            .service(web::resource("/get").route(web::get().to(account_manage::get_all)))
            .service(web::resource("/new").route(web::post().to(account_manage::new)))
            .service(web::resource("/update").route(web::patch().to(account_manage::update)))
            .service(web::resource("/delete").route(web::delete().to(account_manage::delete))))
        .service(web::scope("/script")
            .service(web::resource("/call").route(web::post().to(script_caller::run)))
            .service(web::resource("/get").route(web::get().to(script_caller::get))));

    #[cfg(not(feature = "individual"))]
    let api_scope = api_scope
        .service(web::resource("/manage/register_help").route(web::get().to(system_manage::register_help)));

    cfg.service(api_scope.wrap(user_auth()));
}

//         .service(
//             web::resource("/{id}")
//             .route(web::request_type().to(manage::fn)),
