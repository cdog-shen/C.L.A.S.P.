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
        .service(web::scope("/token")
            .service(web::resource("/gen").route(web::post().to(token::generate))))
        .service(web::scope("/file")
            .service(web::resource("/check").route(web::get().to(file_manage::check)))
            .service(web::resource("/download/{path:.*}").route(web::get().to(file_manage::download)))
            .service(web::resource("/upload").route(web::post().to(file_manage::upload)))
            .service(web::resource("/delete").route(web::delete().to(file_manage::delete))))
        .service(web::scope("/directory")
            .service(web::resource("/check").route(web::get().to(dir_manage::check)))
            .service(web::resource("/list").route(web::get().to(dir_manage::list))));

    #[cfg(not(feature = "individual"))]
    let api_scope = api_scope
        .service(web::resource("/manage/register_help").route(web::get().to(system_manage::register_help)));

    cfg.service(api_scope.wrap(user_auth()));
}

//         .service(
//             web::resource("/{id}")
//             .route(web::request_type().to(manage::fn)),
