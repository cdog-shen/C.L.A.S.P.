use diesel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::model::schema::worker_node::{self, dsl::*};

#[derive(Queryable, Selectable, Insertable, AsChangeset, Debug, Clone, Serialize, Deserialize)]
#[diesel(table_name = worker_node)]
pub struct WorkerNodeModel {
    pub node_id: String,
    pub hostname: String,
    pub platform: String,
    pub tags: serde_json::Value,
    pub interpreters: serde_json::Value,
    pub capacity: i32,
    pub active: i32,
    pub generation: i64,
    pub state: String,
    pub last_heartbeat: chrono::NaiveDateTime,
    pub update_time: chrono::NaiveDateTime,
    pub management_url: String,
}

impl WorkerNodeModel {
    pub fn get_all(conn: &mut PgConnection) -> Result<Vec<Self>, (u8, String)> {
        worker_node
            .select(Self::as_select())
            .load(conn)
            .map_err(|error| (0, error.to_string()))
    }

    pub fn upsert(&self, conn: &mut PgConnection) -> Result<usize, (u8, String)> {
        diesel::insert_into(worker_node)
            .values(self)
            .on_conflict(node_id)
            .do_update()
            .set(self)
            .execute(conn)
            .map_err(|error| (0, error.to_string()))
    }
}
