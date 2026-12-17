use chrono::{self, Local};
use diesel::{
    prelude::*,
    result::{DatabaseErrorKind, Error::NotFound},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::schema::user_table::{self, dsl::*};

static UNKNOW_ERROR_CODE: u8 = 0;
static BAD_REQUEST_CODE: u8 = 1;

pub const AUTH_SOURCE_DB: &str = "db";
pub const AUTH_SOURCE_LDAP: &str = "ldap";

/// The structure of the user stored in the database.
#[derive(Queryable, Selectable, Debug, Serialize, Deserialize, Insertable)]
#[diesel(table_name = user_table)]
pub struct UserModel {
    pub id: i32,
    pub username: String,
    pub passwd: String,
    pub is_enable: bool,
    pub full_name: String,
    pub contact: serde_json::Value,
    pub last_login: chrono::NaiveDateTime,
    pub update_time: chrono::NaiveDateTime,
    pub auth_source: String,
}

#[derive(Queryable, Selectable, Debug, Serialize, Deserialize, Insertable, AsChangeset)]
#[diesel(table_name = user_table)]
pub struct UserInputStream {
    pub id: Option<i32>,
    pub username: Option<String>,
    pub passwd: Option<String>,
    pub is_enable: Option<bool>,
    pub full_name: Option<String>,
    pub contact: Option<serde_json::Value>,
    pub last_login: Option<chrono::NaiveDateTime>,
    pub update_time: Option<chrono::NaiveDateTime>,
    pub auth_source: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserOutputStream {
    pub id: Option<i32>,
    pub username: Option<String>,
    pub is_enable: Option<bool>,
    pub full_name: Option<String>,
    pub contact: Option<serde_json::Value>,
    pub last_login: Option<chrono::NaiveDateTime>,
    pub update_time: Option<chrono::NaiveDateTime>,
    pub auth_source: Option<String>,
}

impl UserOutputStream {
    fn from_model(user_info: UserModel) -> Result<Self, String> {
        Ok(UserOutputStream {
            id: Some(user_info.id),
            username: Some(user_info.username),
            is_enable: Some(user_info.is_enable),
            full_name: Some(user_info.full_name),
            contact: Some(user_info.contact),
            last_login: Some(user_info.last_login),
            update_time: Some(user_info.update_time),
            auth_source: Some(user_info.auth_source),
        })
    }
}

impl UserInputStream {
    pub fn from_map(map: Map<String, Value>) -> Result<Self, String> {
        let user_id = match map.get("id") {
            None => None,
            Some(value) => {
                let value = value
                    .as_i64()
                    .ok_or("`id` field MUST be an integer in i32 range".to_string())?;
                Some(
                    i32::try_from(value)
                        .map_err(|_| "`id` field MUST be in i32 range".to_string())?,
                )
            }
        };
        let user_name = optional_string(&map, "username")?;
        if user_name
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
        {
            return Err("`username` field MUST NOT be empty".to_string());
        }

        Ok(UserInputStream {
            id: user_id,
            username: user_name,
            passwd: optional_string(&map, "passwd")?,
            is_enable: optional_bool(&map, "is_enable")?,
            full_name: optional_string(&map, "full_name")?,
            contact: map.get("contact").cloned(),
            last_login: None,
            auth_source: optional_string(&map, "auth_source")?,
            update_time: Some(Local::now().naive_local()),
        })
    }
}

fn optional_string(map: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("`{key}` field MUST be string")),
    }
}

fn optional_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("`{key}` field MUST be boolean")),
    }
}

// query implement
impl UserModel {
    /// get user by username
    /// need by middleware
    pub fn get_user_by_username(
        user_name: &str,
        conn: &mut PgConnection,
    ) -> Result<UserOutputStream, (u8, String)> {
        match user_table
            .filter(is_enable.eq(true))
            .filter(username.eq(user_name))
            .select(UserModel::as_select())
            .get_result::<UserModel>(conn)
        {
            Ok(user_model) => match UserOutputStream::from_model(user_model) {
                Ok(the_struct) => Ok(the_struct),
                Err(e) => Err((UNKNOW_ERROR_CODE, e)),
            },
            Err(NotFound) => Err((BAD_REQUEST_CODE, format!("NotFound {user_name}."))),
            Err(e) => Err((UNKNOW_ERROR_CODE, format!("Unknow Error: {e}."))),
        }
    }

    /// get user by username
    pub fn get_user_by_id(
        uid: i32,
        conn: &mut PgConnection,
    ) -> Result<UserOutputStream, (u8, String)> {
        match user_table
            .find(uid)
            .select(UserModel::as_select())
            .get_result::<UserModel>(conn)
        {
            Ok(user_model) => match UserOutputStream::from_model(user_model) {
                Ok(the_struct) => Ok(the_struct),
                Err(e) => Err((UNKNOW_ERROR_CODE, e)),
            },
            Err(NotFound) => Err((BAD_REQUEST_CODE, format!("NotFound {uid}."))),
            Err(e) => Err((UNKNOW_ERROR_CODE, format!("Unknow Error: {e}."))),
        }
    }

    pub fn get_login_user_by_username(
        user_name: &str,
        conn: &mut PgConnection,
    ) -> Result<UserModel, (u8, String)> {
        match user_table
            .filter(is_enable.eq(true))
            .filter(username.eq(user_name))
            .select(UserModel::as_select())
            .get_result::<UserModel>(conn)
        {
            Ok(user_model) => Ok(user_model),
            Err(NotFound) => Err((BAD_REQUEST_CODE, "Login Failed.".to_string())),
            Err(e) => Err((UNKNOW_ERROR_CODE, format!("Unknow Error: {e}."))),
        }
    }

    /// get user full data
    pub fn get_user_info_with_filter(
        filter: &Map<String, Value>,
        conn: &mut PgConnection,
    ) -> Result<Vec<UserOutputStream>, (u8, String)> {
        let mut query = user_table.into_boxed().select(UserModel::as_select());

        for (q_k, q_v) in filter.iter() {
            match q_k.as_str() {
                "username" => {
                    if let Some(value) = q_v.as_str() {
                        query = query.filter(username.eq(value));
                    }
                }
                "is_enable" => {
                    if let Some(value) = q_v.as_bool() {
                        query = query.filter(is_enable.eq(value));
                    }
                }
                "full_name" => {
                    if let Some(value) = q_v.as_str() {
                        let pattern = format!("%{value}%");
                        query = query.filter(full_name.like(pattern));
                    }
                }
                _ => continue,
            }
        }

        match query.get_results::<UserModel>(conn) {
            Ok(vec_user_info) => Ok(vec_user_info
                .into_iter()
                .map(|user_model| {
                    UserOutputStream::from_model(user_model).unwrap_or_else(|e| UserOutputStream {
                        id: None,
                        username: None,
                        is_enable: None,
                        full_name: Some(e),
                        contact: None,
                        last_login: None,
                        update_time: None,
                        auth_source: None,
                    })
                })
                .collect()),
            Err(e) => Err((UNKNOW_ERROR_CODE, e.to_string())),
        }
    }
}

// update query
impl UserModel {
    /// creat a user (not enable it)
    pub fn new_user(
        user_info: &UserInputStream,
        conn: &mut PgConnection,
    ) -> Result<String, (u8, String)> {
        let user_name = match user_info.username.as_deref() {
            Some(name) => name,
            None => return Err((BAD_REQUEST_CODE, "Missing `username` field.".to_string())),
        };
        match diesel::insert_into(user_table)
            .values(user_info)
            .execute(conn)
        {
            Ok(num_of_change) => Ok(format!("User {user_name} created. line: {num_of_change}")),
            Err(diesel::result::Error::DatabaseError(DatabaseErrorKind::UniqueViolation, _)) => {
                Err((
                    BAD_REQUEST_CODE,
                    format!("Username already exists: {user_name}"),
                ))
            }
            Err(err) => Err((UNKNOW_ERROR_CODE, err.to_string())),
        }
    }

    /// update an user's data
    pub fn update_user_by_id(
        user_info: &UserInputStream,
        conn: &mut PgConnection,
    ) -> Result<usize, (u8, String)> {
        let user_id = match user_info.id {
            Some(user_id) => user_id,
            None => return Err((BAD_REQUEST_CODE, "Missing `id` field.".to_string())),
        };
        match diesel::update(user_table.filter(id.eq(user_id)))
            .set(user_info)
            .execute(conn)
        {
            Ok(num_of_eff) => match num_of_eff {
                0 => Err((BAD_REQUEST_CODE, format!("id: {user_id} not found"))),
                _ => Ok(num_of_eff),
            },
            Err(diesel::result::Error::DatabaseError(DatabaseErrorKind::UniqueViolation, _)) => {
                Err((BAD_REQUEST_CODE, "Username already exists".to_string()))
            }
            Err(e) => Err((UNKNOW_ERROR_CODE, e.to_string())),
        }
    }

    /// refresh user's last login time
    pub fn update_last_login(
        user_name: &str,
        conn: &mut PgConnection,
    ) -> Result<usize, (u8, String)> {
        match diesel::update(user_table.filter(username.eq(user_name)))
            .set(last_login.eq(chrono::Local::now().naive_local()))
            .execute(conn)
        {
            Ok(num_of_eff) => match num_of_eff {
                0 => Err((BAD_REQUEST_CODE, "User CAN NOT be found".to_string())),
                _ => Ok(num_of_eff),
            },
            Err(e) => Err((UNKNOW_ERROR_CODE, e.to_string())),
        }
    }
}
