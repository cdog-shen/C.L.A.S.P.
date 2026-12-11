use chrono::Local;
use diesel::{prelude::*, result::Error::NotFound};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::model::schema::job_log::{self, dsl::*};

static UNKNOW_ERROR_CODE: u8 = 0;
static BAD_REQUEST_CODE: u8 = 1;

#[derive(Queryable, Selectable, Debug, Clone, Serialize, Deserialize, Insertable, AsChangeset)]
#[diesel(table_name = job_log)]
pub struct JobLogModel {
    pub id: String,
    pub script: String,
    pub exec_type: String,
    pub commander: String,
    pub worker: String,
    pub status: i16,
    pub params: serde_json::Value,
    pub result: String,
    pub finish_time: String,
    pub update_time: chrono::NaiveDateTime,
    pub comment: String,
    pub parent_id: Option<String>,
    pub cron_id: Option<String>,
    pub interpreter: String,
    pub platform: Option<String>,
    pub dispatch_config: serde_json::Value,
    pub expected_count: i32,
    pub execution_timeout_ms: i64,
}

#[derive(Queryable, Selectable, Serialize, Deserialize, Insertable, AsChangeset)]
#[diesel(table_name = job_log)]
pub struct JobLogInfo {
    pub id: Option<String>,
    pub script: Option<String>,
    pub exec_type: Option<String>,
    pub commander: Option<String>,
    pub worker: Option<String>,
    pub status: Option<i16>,
    pub params: Option<serde_json::Value>,
    pub result: Option<String>,
    pub finish_time: Option<String>,
    pub update_time: Option<chrono::NaiveDateTime>,
    pub comment: Option<String>,
    pub parent_id: Option<String>,
    pub cron_id: Option<String>,
    pub interpreter: Option<String>,
    pub platform: Option<String>,
    pub dispatch_config: Option<serde_json::Value>,
    pub expected_count: Option<i32>,
    pub execution_timeout_ms: Option<i64>,
}

impl JobLogInfo {
    pub fn from_map(map: Map<String, Value>) -> Result<Self, String> {
        Ok(Self {
            id: map.get("id").and_then(|v| v.as_str().map(str::to_owned)),
            script: map
                .get("script")
                .and_then(|v| v.as_str().map(str::to_owned)),
            exec_type: map
                .get("exec_type")
                .and_then(|v| v.as_str().map(str::to_owned)),
            commander: map
                .get("commander")
                .and_then(|v| v.as_str().map(str::to_owned)),
            worker: Some(
                map.get("worker")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ),
            status: map
                .get("status")
                .and_then(|v| v.as_i64().map(|value| value as i16)),
            params: map.get("params").cloned(),
            result: Some(
                map.get("result")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_else(|| "{}".to_owned()),
            ),
            finish_time: Some(
                map.get("finish_time")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ),
            comment: Some(
                map.get("comment")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ),
            update_time: Some(Local::now().naive_local()),
            parent_id: map
                .get("parent_id")
                .and_then(|v| v.as_str().map(str::to_owned)),
            cron_id: map
                .get("cron_id")
                .and_then(|v| v.as_str().map(str::to_owned)),
            interpreter: Some(
                map.get("interpreter")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .to_owned(),
            ),
            platform: map
                .get("platform")
                .and_then(|v| v.as_str().map(str::to_owned)),
            dispatch_config: Some(
                map.get("dispatch_config")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            ),
            expected_count: Some(
                map.get("expected_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(1) as i32,
            ),
            execution_timeout_ms: Some(
                map.get("execution_timeout_ms")
                    .and_then(Value::as_i64)
                    .unwrap_or(30_000),
            ),
        })
    }
}

impl JobLogModel {
    pub fn get_log_by_id(log_id: &str, conn: &mut PgConnection) -> Result<Self, (u8, String)> {
        job_log
            .filter(id.eq(log_id))
            .first(conn)
            .map_err(|error| match error {
                NotFound => (BAD_REQUEST_CODE, format!("id: {log_id} not found")),
                _ => (UNKNOW_ERROR_CODE, error.to_string()),
            })
    }

    pub fn get_log_by_id_for_update(
        log_id: &str,
        conn: &mut PgConnection,
    ) -> Result<Self, (u8, String)> {
        job_log
            .filter(id.eq(log_id))
            .for_update()
            .first(conn)
            .map_err(|error| match error {
                NotFound => (BAD_REQUEST_CODE, format!("id: {log_id} not found")),
                _ => (UNKNOW_ERROR_CODE, error.to_string()),
            })
    }

    pub fn get_children(parent: &str, conn: &mut PgConnection) -> Result<Vec<Self>, (u8, String)> {
        job_log
            .filter(parent_id.eq(parent))
            .select(Self::as_select())
            .load(conn)
            .map_err(|error| (UNKNOW_ERROR_CODE, error.to_string()))
    }

    pub fn get_logs_with_filter(
        filter: &Map<String, Value>,
        conn: &mut PgConnection,
    ) -> Result<Vec<Self>, (u8, String)> {
        let mut query = job_log.into_boxed().select(Self::as_select());
        for (key, value) in filter {
            let Some(value) = value.as_str() else {
                continue;
            };
            match key.as_str() {
                "id" => query = query.filter(id.eq(value)),
                "exec_type" => query = query.filter(exec_type.eq(value)),
                "worker" => query = query.filter(worker.eq(value)),
                "parent_id" => query = query.filter(parent_id.eq(value)),
                "cron_id" => query = query.filter(cron_id.eq(value)),
                "platform" => query = query.filter(platform.eq(value)),
                _ => {}
            }
        }
        query
            .get_results(conn)
            .map_err(|error| (UNKNOW_ERROR_CODE, error.to_string()))
    }

    pub fn new_log(info: &JobLogInfo, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        diesel::insert_into(job_log)
            .values(info)
            .execute(conn)
            .map_err(|error| (UNKNOW_ERROR_CODE, error.to_string()))
    }

    pub fn update_log(info: &JobLogInfo, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        let log_id = info
            .id
            .as_ref()
            .ok_or((BAD_REQUEST_CODE, "id missing".to_owned()))?;
        match diesel::update(job_log.filter(id.eq(log_id)))
            .set(info)
            .execute(conn)
        {
            Ok(0) => Err((BAD_REQUEST_CODE, format!("id: {log_id} not found"))),
            Ok(count) => Ok(count),
            Err(error) => Err((UNKNOW_ERROR_CODE, error.to_string())),
        }
    }

    pub fn delete_log(log_id: &String, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        match diesel::delete(job_log.filter(id.eq(log_id))).execute(conn) {
            Ok(count) => Ok(count),
            Err(NotFound) => Err((BAD_REQUEST_CODE, format!("id: {log_id} not found"))),
            Err(error) => Err((UNKNOW_ERROR_CODE, error.to_string())),
        }
    }
}
