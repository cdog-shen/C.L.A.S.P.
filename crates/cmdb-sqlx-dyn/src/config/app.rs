use actix_web::{ResponseError, error::InternalError, web};
use log::info;
use share_lib::{
    data_structure::MailManErr,
    err_mapping::MailManErrResponser,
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

pub fn config_services(cfg: &mut web::ServiceConfig) {
    cfg.app_data(web::JsonConfig::default().error_handler(|err, _req| {
        let response = MailManErrResponser::mapping_from_mme(MailManErr::new(
            400,
            "Bad Request",
            Some(format!("Invalid JSON request: {err}")),
            0,
        ));
        InternalError::from_response(err, response.error_response()).into()
    }));

    log_info!("Configuring routes...");
    cfg.service(
        web::resource("/api/hey")
            .route(web::get().to(hey_hi_hello::hey))
            .route(web::post().to(hey_hi_hello::hey)),
    );
    cfg.service(web::resource("/api/version").route(web::get().to(version::get)));
    cfg.service(web::resource("/api/hey/db").route(web::get().to(hey_hi_hello::db_health)));

    #[cfg(not(feature = "individual"))]
    cfg.service(
        web::resource("/api/manage/refresh_master")
            .route(web::post().to(system_manage::refresh_master)),
    );

    let api_scope = web::scope("/api")
        .service(web::resource("/reload").route(web::post().to(system_manage::reload_config)))
        .service(
            web::resource("/model")
                .route(web::get().to(model_manage::list_models))
                .route(web::post().to(model_manage::create_model)),
        )
        .service(web::resource("/model/{table}").route(web::get().to(model_manage::get_model)))
        .service(
            web::resource("/model/{table}/migration")
                .route(web::post().to(model_manage::create_migration)),
        )
        .service(
            web::resource("/migration").route(web::get().to(migration_manage::list_migrations)),
        )
        .service(
            web::resource("/migration/{id}").route(web::get().to(migration_manage::get_migration)),
        )
        .service(
            web::resource("/migration/{id}/apply")
                .route(web::post().to(migration_manage::apply_migration)),
        )
        .service(
            web::resource("/discovery/table").route(web::get().to(discovery_manage::list_tables)),
        )
        .service(
            web::resource("/discovery/table/{schema}/{table}")
                .route(web::get().to(discovery_manage::get_table)),
        )
        .service(web::resource("/table/query").route(web::get().to(table_manage::query_table)))
        .service(web::resource("/table/new").route(web::post().to(table_manage::new_table)))
        .service(web::resource("/table/update").route(web::patch().to(table_manage::update_table)))
        .service(
            web::resource("/table/delete").route(web::delete().to(table_manage::delete_table)),
        );

    #[cfg(not(feature = "individual"))]
    let api_scope = api_scope.service(
        web::resource("/manage/register_help").route(web::get().to(system_manage::register_help)),
    );

    cfg.service(api_scope.wrap(user_auth()));
}
