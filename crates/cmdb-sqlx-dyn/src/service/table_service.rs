use serde_json::Value;
use sqlx::PgPool;

use share_lib::data_structure::{MailManErr, MailManOk};

use crate::model::{
    catalog,
    definition::validate_table_name,
    discovery,
    error::bad_request,
    record::{
        self, DeleteRecordRequest, NewRecordRequest, RecordTarget, TableQueryRequest,
        UpdateRecordRequest,
    },
};

use super::map_model_error;

pub async fn query_records(
    request: TableQueryRequest,
    pool: &PgPool,
) -> Result<MailManOk<'static, Vec<Value>>, MailManErr<'static, String>> {
    let target = resolve_target(request.schema.as_deref(), &request.table, pool).await?;
    let records = record::query_records(pool, &target, request)
        .await
        .map_err(|error| map_model_error("Service: Query records", error))?;
    Ok(MailManOk::new(200, "Service: Query records", Some(records)))
}

pub async fn insert_record(
    request: NewRecordRequest,
    pool: &PgPool,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    let target = resolve_target(request.schema.as_deref(), &request.table, pool).await?;
    let record = record::insert_record(pool, &target, request.new)
        .await
        .map_err(|error| map_model_error("Service: Insert record", error))?;
    Ok(MailManOk::new(200, "Service: Insert record", Some(record)))
}

pub async fn update_record(
    request: UpdateRecordRequest,
    pool: &PgPool,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    let target = resolve_target(request.schema.as_deref(), &request.table, pool).await?;
    let record = record::update_record(pool, &target, request.update)
        .await
        .map_err(|error| map_model_error("Service: Update record", error))?;
    Ok(MailManOk::new(200, "Service: Update record", Some(record)))
}

pub async fn delete_record(
    request: DeleteRecordRequest,
    pool: &PgPool,
) -> Result<MailManOk<'static, Value>, MailManErr<'static, String>> {
    let target = resolve_target(request.schema.as_deref(), &request.table, pool).await?;
    let record = record::delete_record(pool, &target, request.delete)
        .await
        .map_err(|error| map_model_error("Service: Delete record", error))?;
    Ok(MailManOk::new(200, "Service: Delete record", Some(record)))
}

async fn resolve_target(
    schema_name: Option<&str>,
    table_name: &str,
    pool: &PgPool,
) -> Result<RecordTarget, MailManErr<'static, String>> {
    if let Some(schema_name) = schema_name {
        return discovery::get_table(pool, schema_name, table_name)
            .await
            .map_err(|error| map_model_error("Service: Discover table", error))?
            .map(RecordTarget::Discovered)
            .ok_or_else(|| {
                map_model_error(
                    "Service: Discover table",
                    bad_request(format!("Table `{schema_name}.{table_name}` was not found")),
                )
            });
    }

    validate_table_name(table_name)
        .map_err(|error| map_model_error("Service: Resolve model", bad_request(error)))?;
    let model = catalog::get_model_by_name(pool, table_name)
        .await
        .map_err(|error| map_model_error("Service: Resolve model", error))?
        .ok_or_else(|| {
            map_model_error(
                "Service: Resolve model",
                bad_request(format!("Model `{table_name}` was not found")),
            )
        })?;
    if model.status != "active" {
        return Err(map_model_error(
            "Service: Resolve model",
            bad_request(format!("Model `{table_name}` is not active")),
        ));
    }
    let definition = model.active_definition.ok_or_else(|| {
        map_model_error(
            "Service: Resolve model",
            bad_request(format!("Model `{table_name}` has no active definition")),
        )
    })?;
    Ok(RecordTarget::Managed(definition))
}
