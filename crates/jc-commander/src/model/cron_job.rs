use chrono::Local;
use diesel::{prelude::*, result::Error::NotFound};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::schema::cron_job::{self, dsl::*};

static UNKNOW_ERROR_CODE: u8 = 0;
static BAD_REQUEST_CODE: u8 = 1;

#[derive(Queryable, Selectable, Debug, Serialize, Deserialize, Insertable, AsChangeset, Clone)]
#[diesel(table_name = cron_job)]
pub struct CronJobModel {
    pub id: String,
    pub script: String,
    pub frequency: i64,
    pub times: i64,
    pub params: serde_json::Value,
    pub comment: String,
    pub is_enable: bool,
    pub launch_at: chrono::NaiveDateTime,
    pub update_time: chrono::NaiveDateTime,
    pub interpreter: String,
    pub selector: serde_json::Value,
    pub dispatch_mode: String,
    pub node_count: Option<i64>,
    pub execution_timeout_ms: i64,
}

#[derive(Queryable, Selectable, Serialize, Deserialize, Insertable, AsChangeset)]
#[diesel(table_name = cron_job)]
pub struct CronJobInfo {
    pub id: Option<String>,
    pub script: Option<String>,
    pub frequency: Option<i64>,
    pub times: Option<i64>,
    pub params: Option<serde_json::Value>,
    pub comment: Option<String>,
    pub is_enable: Option<bool>,
    pub launch_at: Option<chrono::NaiveDateTime>,
    pub update_time: Option<chrono::NaiveDateTime>,
    pub interpreter: Option<String>,
    pub selector: Option<serde_json::Value>,
    pub dispatch_mode: Option<String>,
    pub node_count: Option<i64>,
    pub execution_timeout_ms: Option<i64>,
}

impl CronJobInfo {
    pub fn from_map(map: Map<String, Value>) -> Result<Self, String> {
        Ok(Self {
            id: map.get("id").and_then(|v| v.as_str().map(str::to_owned)),
            script: map
                .get("script")
                .and_then(|v| v.as_str().map(str::to_owned)),
            frequency: map.get("frequency").and_then(Value::as_i64),
            times: map.get("times").and_then(Value::as_i64),
            params: map.get("params").cloned(),
            comment: map
                .get("comment")
                .and_then(|v| v.as_str().map(str::to_owned)),
            is_enable: map.get("is_enable").and_then(Value::as_bool),
            launch_at: map.get("launch_at").and_then(|value| {
                value.as_str().and_then(|value| {
                    chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S").ok()
                })
            }),
            update_time: Some(Local::now().naive_local()),
            interpreter: map
                .get("interpreter")
                .and_then(Value::as_str)
                .map(str::to_owned),
            selector: map.get("selector").cloned(),
            dispatch_mode: map
                .get("dispatch")
                .and_then(|value| value.get("mode"))
                .and_then(Value::as_str)
                .or_else(|| map.get("dispatch_mode").and_then(Value::as_str))
                .map(str::to_owned),
            node_count: map
                .get("dispatch")
                .and_then(|value| value.get("node_count"))
                .and_then(Value::as_i64)
                .or_else(|| map.get("node_count").and_then(Value::as_i64)),
            execution_timeout_ms: map.get("execution_timeout_ms").and_then(Value::as_i64),
        })
    }
}

impl CronJobModel {
    pub fn get_crons_with_filter(
        filter: &Map<String, Value>,
        conn: &mut PgConnection,
    ) -> Result<Vec<Self>, (u8, String)> {
        let mut query = cron_job.into_boxed().select(Self::as_select());
        for (key, value) in filter {
            match key.as_str() {
                "id" => {
                    if let Some(value) = value.as_str() {
                        query = query.filter(id.eq(value));
                    }
                }
                "script" => {
                    if let Some(value) = value.as_str() {
                        query = query.filter(script.eq(value));
                    }
                }
                "is_enable" => {
                    if let Some(value) = value.as_bool() {
                        query = query.filter(is_enable.eq(value));
                    }
                }
                _ => {}
            }
        }
        query
            .get_results(conn)
            .map_err(|error| (UNKNOW_ERROR_CODE, error.to_string()))
    }

    pub fn new_cron(info: &CronJobInfo, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        diesel::insert_into(cron_job)
            .values(info)
            .execute(conn)
            .map_err(|error| (UNKNOW_ERROR_CODE, error.to_string()))
    }

    pub fn update_cron(info: &CronJobInfo, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        let cron_id = info
            .id
            .as_ref()
            .ok_or((BAD_REQUEST_CODE, "id missing".to_owned()))?;
        match diesel::update(cron_job.filter(id.eq(cron_id)))
            .set(info)
            .execute(conn)
        {
            Ok(0) => Err((BAD_REQUEST_CODE, format!("id: {cron_id} not found"))),
            Ok(count) => Ok(count),
            Err(error) => Err((UNKNOW_ERROR_CODE, error.to_string())),
        }
    }

    pub fn next_round(cron_id: &String, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        match diesel::update(cron_job.filter(id.eq(cron_id)))
            .set(times.eq(times + 1))
            .execute(conn)
        {
            Ok(0) => Err((BAD_REQUEST_CODE, format!("id: {cron_id} not found"))),
            Ok(count) => Ok(count),
            Err(error) => Err((UNKNOW_ERROR_CODE, error.to_string())),
        }
    }

    pub fn delete_cron(cron_id: &String, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        match diesel::delete(cron_job.filter(id.eq(cron_id))).execute(conn) {
            Ok(count) => Ok(count),
            Err(NotFound) => Err((BAD_REQUEST_CODE, format!("id: {cron_id} not found"))),
            Err(error) => Err((UNKNOW_ERROR_CODE, error.to_string())),
        }
    }
}
