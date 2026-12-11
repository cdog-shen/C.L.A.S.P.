use std::{
    io::SeekFrom,
    path::{Path, PathBuf},
    sync::Arc,
};

use actix_web::{App, HttpResponse, HttpServer, web};
use chrono::Local;
use serde::Deserialize;
use share_lib::{
    cfg_reader::read_config,
    data_structure::MailManErr,
    err_mapping::MailManErrResponser,
    jc_protocol::*,
    middleware::user_auth::{UserAuth, UserAuthConfig},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{
    config::worker::AllConfigs,
    infra::{executor::ExecutorPools, mq_consumer::QUEUE_STATS},
};

const MAX_LOG_BYTES: u64 = 256 * 1024;
const MAX_LOG_LINES: usize = 1_000;

#[derive(Debug, Deserialize)]
struct InspectQuery {
    lines: Option<usize>,
}

pub async fn start(
    config: Arc<AllConfigs>,
    pools: Arc<ExecutorPools>,
) -> Result<actix_web::dev::Server, String> {
    let address = format!(
        "{}:{}",
        config.management_listen_addr, config.management_port
    );
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(config.clone()))
            .app_data(web::Data::new(pools.clone()))
            .wrap(UserAuth::new(UserAuthConfig {
                master_addr: config.master_addr.clone(),
                master_port: config.master_port,
                subsys_name: config.register_name.clone(),
                subsys_uuid: config.node_id.clone(),
                authenticate_bypass: Vec::new(),
            }))
            .service(web::resource("/api/manage/inspect").route(web::get().to(inspect)))
    })
    .bind(&address)
    .map_err(|error| format!("unable to bind management endpoint {address}: {error}"))?;
    log::info!("Worker management endpoint listening on {address}");
    Ok(server.run())
}

async fn inspect(
    config: web::Data<Arc<AllConfigs>>,
    pools: web::Data<Arc<ExecutorPools>>,
    query: web::Query<InspectQuery>,
) -> Result<HttpResponse, MailManErrResponser> {
    let lines = query.lines.unwrap_or(200).min(MAX_LOG_LINES);
    let logs = read_logs(&config, lines).await.map_err(|error| {
        MailManErrResponser::mapping_from_mme(MailManErr::new(
            500,
            "Service: Worker Inspect - Logs",
            Some(error),
            1,
        ))
    })?;
    let capabilities = pools.capabilities();
    let interpreters = config
        .interpreters
        .iter()
        .map(|(name, profile)| {
            let capability = capabilities.iter().find(|item| item.name == *name);
            InterpreterInspection {
                name: name.clone(),
                home: profile.home.to_string_lossy().into_owned(),
                executable: profile.executable_path().to_string_lossy().into_owned(),
                executor_binary: profile
                    .executor_path(&config.executor_path)
                    .to_string_lossy()
                    .into_owned(),
                requirements: profile
                    .requirements
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned()),
                pool_size: profile.pool_size,
                capacity: capability.map_or(0, |item| item.capacity),
                active: capability.map_or(0, |item| item.active),
                python_version: capability
                    .map_or_else(String::new, |item| item.python_version.clone()),
            }
        })
        .collect();
    let prefix = &config.mq_queue_prefix;
    let queues = vec![
        QueueInspection {
            name: format!("{prefix}.node.{}.sync", config.node_id),
            kind: "task_sync".to_owned(),
            routing_key: format!("{}.sync", config.node_id),
            in_flight: QUEUE_STATS.get("sync"),
        },
        QueueInspection {
            name: format!("{prefix}.node.{}.async", config.node_id),
            kind: "task_async".to_owned(),
            routing_key: format!("{}.async", config.node_id),
            in_flight: QUEUE_STATS.get("async"),
        },
        QueueInspection {
            name: format!("{prefix}.task_reports"),
            kind: "report".to_owned(),
            routing_key: "task".to_owned(),
            in_flight: 0,
        },
        QueueInspection {
            name: format!("{prefix}.node_events"),
            kind: "node_event".to_owned(),
            routing_key: "node".to_owned(),
            in_flight: 0,
        },
    ];
    Ok(HttpResponse::Ok().json(WorkerInspection {
        node_id: config.node_id.clone(),
        hostname: std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_else(|_| config.node_id.clone()),
        platform: TargetPlatform::current(),
        tags: config.tags.iter().cloned().collect(),
        state: if pools.capacity() > 0 {
            "ready".to_owned()
        } else {
            "degraded".to_owned()
        },
        capacity: pools.capacity(),
        active: pools.active(),
        interpreters,
        processes: pools.processes(),
        queues,
        logs,
        reported_at: Local::now().to_rfc3339(),
    }))
}

async fn read_logs(config: &AllConfigs, lines: usize) -> Result<Vec<LogInspection>, String> {
    let mut sources = vec![PathBuf::from(&config.log_path)];
    let mut executor_log = std::fs::File::open(&config.executor_config).map_err(|error| {
        format!(
            "unable to open {}: {error}",
            config.executor_config.display()
        )
    })?;
    let executor_config = read_config(&mut executor_log)
        .map_err(|error| format!("unable to read executor log config: {error:?}"))?;
    if let Some(path) = executor_config["server_config"]["log_path"].as_str() {
        sources.push(PathBuf::from(path));
    }
    let mut logs = Vec::new();
    for path in sources {
        logs.push(read_log_tail(&path, lines).await?);
    }
    Ok(logs)
}

async fn read_log_tail(path: &Path, lines: usize) -> Result<LogInspection, String> {
    if !path.exists() {
        return Ok(LogInspection {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
            content: String::new(),
        });
    }
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|error| format!("unable to open {}: {error}", path.display()))?;
    let size = file
        .metadata()
        .await
        .map_err(|error| format!("unable to inspect {}: {error}", path.display()))?
        .len();
    file.seek(SeekFrom::Start(size.saturating_sub(MAX_LOG_BYTES)))
        .await
        .map_err(|error| format!("unable to seek {}: {error}", path.display()))?;
    let mut buffer = Vec::new();
    file.take(MAX_LOG_BYTES)
        .read_to_end(&mut buffer)
        .await
        .map_err(|error| format!("unable to read {}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&buffer);
    let content = text
        .lines()
        .rev()
        .take(lines)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    Ok(LogInspection {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: path.to_string_lossy().into_owned(),
        content,
    })
}
