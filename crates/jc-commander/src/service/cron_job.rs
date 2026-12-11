use std::sync::Mutex;

use actix_web::web;
use diesel::{
    PgConnection,
    r2d2::{ConnectionManager, Pool},
};
use serde_json::{Map, Value};
use share_lib::data_structure::{MailManErr, MailManOk};

use crate::model::cron_job::*;

pub async fn get_all<'a>(
    filter: Map<String, Value>,
    pool: &web::Data<Pool<ConnectionManager<PgConnection>>>,
) -> Result<MailManOk<'a, Vec<CronJobModel>>, MailManErr<'a, String>> {
    match CronJobModel::get_crons_with_filter(&filter, &mut pool.get().unwrap()) {
        Ok(msg) => Ok(MailManOk::new(200, "Service: All Cron", Some(msg))),
        Err(msg) => match msg.0 {
            1 => Err(MailManErr::new(400, "Service: All Cron", Some(msg.1), 1)),
            _ => Err(MailManErr::new(500, "Service: All Cron", Some(msg.1), 1)),
        },
    }
}

pub async fn new<'a>(
    info: CronJobInfo,
    pool: &web::Data<Pool<ConnectionManager<PgConnection>>>,
) -> Result<MailManOk<'a, String>, MailManErr<'a, String>> {
    let id = uuid::Uuid::new_v4().to_string();
    let cron = CronJobInfo {
        id: Some(id),
        script: info.script.clone(),
        frequency: info.frequency,
        times: info.times,
        params: info.params.clone(),
        comment: Some(info.comment.clone().unwrap_or_default()),
        is_enable: Some(info.is_enable.unwrap_or(false)),
        launch_at: info.launch_at,
        update_time: info.update_time,
        interpreter: Some(
            info.interpreter
                .clone()
                .unwrap_or_else(|| "default".to_owned()),
        ),
        selector: Some(
            info.selector
                .clone()
                .unwrap_or_else(|| serde_json::json!({})),
        ),
        dispatch_mode: Some(
            info.dispatch_mode
                .clone()
                .unwrap_or_else(|| "single".to_owned()),
        ),
        node_count: info.node_count,
        execution_timeout_ms: Some(info.execution_timeout_ms.unwrap_or(30_000)),
    };
    match CronJobModel::new_cron(&cron, &mut pool.get().unwrap()) {
        Ok(msg) => Ok(MailManOk::new(
            200,
            "Service: New Cron",
            Some(format!("Line changed: {msg}")),
        )),
        Err(msg) => match msg.0 {
            1 => Err(MailManErr::new(400, "Service: New Cron", Some(msg.1), 1)),
            _ => Err(MailManErr::new(500, "Service: New Cron", Some(msg.1), 1)),
        },
    }
}

pub async fn update<'a>(
    cron: CronJobInfo,
    pool: &web::Data<Pool<ConnectionManager<PgConnection>>>,
) -> Result<MailManOk<'a, String>, MailManErr<'a, String>> {
    match CronJobModel::update_cron(&cron, &mut pool.get().unwrap()) {
        Ok(msg) => Ok(MailManOk::new(
            200,
            "Service: Update Cron",
            Some(format!("Line changed: {msg}")),
        )),
        Err(msg) => match msg.0 {
            1 => Err(MailManErr::new(400, "Service: Update Cron", Some(msg.1), 1)),
            _ => Err(MailManErr::new(500, "Service: Update Cron", Some(msg.1), 1)),
        },
    }
}

pub async fn delete<'a>(
    id: String,
    pool: &web::Data<Pool<ConnectionManager<PgConnection>>>,
) -> Result<MailManOk<'a, String>, MailManErr<'a, String>> {
    match CronJobModel::delete_cron(&id, &mut pool.get().unwrap()) {
        Ok(msg) => Ok(MailManOk::new(
            200,
            "Service: Delete Cron",
            Some(format!("Line changed: {msg}")),
        )),
        Err(msg) => match msg.0 {
            1 => Err(MailManErr::new(400, "Service: Delete Cron", Some(msg.1), 1)),
            _ => Err(MailManErr::new(500, "Service: Delete Cron", Some(msg.1), 1)),
        },
    }
}

pub async fn refresh(
    flush_flag: &web::Data<Mutex<bool>>,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    *flush_flag.lock().unwrap() = true;
    Ok(MailManOk::new(
        200,
        "Service: Refresh Timing Wheel",
        Some(serde_json::json!({
            "status": "ok",
            "time": chrono::Local::now()
        })),
    ))
}
