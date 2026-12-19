use actix_web::web;
use log::info;
use share_lib::log_info;

use crate::api::*;
use crate::middleware::auth_middleware::{JwtAuth, PermissionCheck, WatchmanPermissionCheck};

// 路由表人工排版：一行一个 service/resource，rustfmt 跳过本函数以保持布局
#[rustfmt::skip]
pub fn config_services(cfg: &mut web::ServiceConfig) {
    log_info!("Configuring routes...");

    // 健康检查（GET/POST /api/hey）：公开端点，单独注册在 /api scope 之外，
    // 不经过鉴权中间件（compose 健康检查与负载均衡探活依赖它）
    cfg.service(
        web::resource("/api/hey")
            .route(web::get().to(hey_hi_hello::hey))
            .route(web::post().to(hey_hi_hello::hey)),
    );
    cfg.service(
        web::resource("/api/auth/login")
            .route(web::post().to(account_manage::login)),
    );
    cfg.service(web::resource("/api/version").route(web::get().to(version::get)));

    cfg.service(
        // API scope 统一完成 JWT 认证；管理资源与旧代理分别使用独立授权策略。
        web::scope("/api")
            // Watchman 管理 API：本地 admin 用户组授权，不查询子系统启停状态。
            .service(web::resource("/reload")
                .route(web::post().to(system_manage::reload_config))
                .wrap(WatchmanPermissionCheck))
            // Auth：身份查询与子系统回源鉴权不做 Watchman 管理授权。
            .service(web::scope("/auth")
                .service(web::resource("/logout")
                    .route(web::post().to(account_manage::logout))
                    .wrap(WatchmanPermissionCheck))
                // 用户 JWT 由 scope 级 JwtAuth 验证；handler 校验子系统身份，
                // 并按子系统 ID 与 body 携带的 method 判定目标子系统权限。
                .service(web::resource("/verify").route(web::post().to(auth_manage::verify)))
                .service(web::resource("/me/{id}").route(web::get().to(account_manage::get_me))))
            // user management
            .service(web::resource("/user")
                .route(web::get().to(account_manage::all_user))
                .route(web::post().to(account_manage::signup))
                .route(web::patch().to(account_manage::user_update))
                .wrap(WatchmanPermissionCheck))
            // group (role) management
            .service(web::resource("/group")
                .route(web::get().to(group_manage::all_group))
                .route(web::post().to(group_manage::new_group))
                .route(web::patch().to(group_manage::update_group))
                .route(web::delete().to(group_manage::delete_group))
                .wrap(WatchmanPermissionCheck))
            // access management
            .service(web::resource("/access")
                .route(web::get().to(access_manage::all_access))
                .route(web::post().to(access_manage::new_access))
                .route(web::patch().to(access_manage::update_access))
                .route(web::delete().to(access_manage::delete_access))
                .wrap(WatchmanPermissionCheck))
            // subsystem management
            .service(web::resource("/subsystem")
                .route(web::get().to(subsys_manage::all_subsys))
                .route(web::post().to(subsys_manage::new_subsys))
                .route(web::patch().to(subsys_manage::update_subsys))
                .route(web::delete().to(subsys_manage::delete_subsys))
                .wrap(WatchmanPermissionCheck))
            // 旧代理仅按目标子系统授权。
            .service(web::scope("/subsystem_call")
                .service(web::resource("/{subsystem_name}").route(web::post().to(subsys_manage::call_subsys)))
                .wrap(PermissionCheck))
            // webhook management
            .service(web::resource("/webhook")
                .route(web::get().to(webhook_manage::all_webhook))
                .route(web::post().to(webhook_manage::new_webhook))
                .route(web::patch().to(webhook_manage::update_webhook))
                .route(web::delete().to(webhook_manage::delete_webhook))
                .wrap(WatchmanPermissionCheck))
            // webhook call
            .service(web::scope("/webhook")
                .service(web::resource("/{token}")
                    .route(web::post().to(webhook_manage::post_webhook))
                    .route(web::get().to(webhook_manage::get_webhook)))
                .wrap(WatchmanPermissionCheck))
            // JwtAuth 最外层先验 token 并注入身份，资源级授权中间件后执行。
            .wrap(JwtAuth),
    );
}

//         .service(
//             web::resource("/{id}")
//                 .route(web::request_type().to(manage::fn)),
