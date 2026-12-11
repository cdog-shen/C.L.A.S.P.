use serde_json::{Value, json};
use sqlx::PgPool;

use share_lib::data_structure::{MailManErr, MailManOk};

use crate::model::{discovery, error::bad_request};

use super::map_model_error;

pub async fn list_tables(
    schema_name: Option<String>,
    pool: &PgPool,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    let tables = discovery::list_tables(pool, schema_name.as_deref())
        .await
        .map_err(|error| map_model_error("Service: List discovered tables", error))?;
    Ok(MailManOk::new(
        200,
        "Service: List discovered tables",
        Some(json!(tables)),
    ))
}

pub async fn get_table(
    schema_name: String,
    table_name: String,
    pool: &PgPool,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    let table = discovery::get_table(pool, &schema_name, &table_name)
        .await
        .map_err(|error| map_model_error("Service: Get discovered table", error))?
        .ok_or_else(|| {
            map_model_error(
                "Service: Get discovered table",
                bad_request(format!("Table `{schema_name}.{table_name}` was not found")),
            )
        })?;
    Ok(MailManOk::new(
        200,
        "Service: Get discovered table",
        Some(json!(table)),
    ))
}
