use std::borrow::Cow;

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, QueryBuilder, types::Json};

use super::{
    definition::{FieldType, ModelDefinition, quote_identifier},
    discovery::DiscoveredTable,
    error::{bad_request, database_error},
};

const DEFAULT_QUERY_LIMIT: i64 = 100;
const MAX_QUERY_LIMIT: i64 = 1000;

fn deserialize_query_filters<'de, D>(deserializer: D) -> Result<Map<String, Value>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    serde_json::from_str(&raw).map_err(serde::de::Error::custom)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableQueryRequest {
    pub table: String,
    pub schema: Option<String>,
    #[serde(default, deserialize_with = "deserialize_query_filters")]
    pub query: Map<String, Value>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub order_by: Option<String>,
    pub order: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRecordRequest {
    pub table: String,
    pub schema: Option<String>,
    pub new: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRecordRequest {
    pub table: String,
    pub schema: Option<String>,
    pub update: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteRecordRequest {
    pub table: String,
    pub schema: Option<String>,
    pub delete: Map<String, Value>,
}

#[derive(Debug, Clone)]
pub enum RecordTarget {
    Managed(ModelDefinition),
    Discovered(DiscoveredTable),
}

impl RecordTarget {
    fn schema_name(&self) -> &str {
        match self {
            Self::Managed(_) => "cmdb_data",
            Self::Discovered(table) => &table.schema_name,
        }
    }

    fn table_name(&self) -> &str {
        match self {
            Self::Managed(definition) => &definition.table_name,
            Self::Discovered(table) => &table.table_name,
        }
    }

    fn qualified_table(&self) -> String {
        format!(
            "{}.{}",
            quote_identifier(self.schema_name()),
            quote_identifier(self.table_name())
        )
    }

    fn primary_key(&self) -> Vec<&str> {
        match self {
            Self::Managed(_) => vec!["id"],
            Self::Discovered(table) => table.primary_key.iter().map(String::as_str).collect(),
        }
    }

    fn columns(&self) -> Vec<TargetColumn<'_>> {
        match self {
            Self::Managed(definition) => {
                let mut columns = vec![TargetColumn {
                    name: "id",
                    data_type: Cow::Borrowed("BIGINT"),
                    is_nullable: false,
                    required_for_insert: false,
                    read_only: true,
                    validator: Some(FieldType::Bigint),
                }];
                columns.extend(definition.fields.iter().map(|field| TargetColumn {
                    name: &field.name,
                    data_type: Cow::Borrowed(field.data_type.as_sql()),
                    is_nullable: !field.required,
                    required_for_insert: field.required,
                    read_only: false,
                    validator: Some(field.data_type),
                }));
                columns
            }
            Self::Discovered(table) => table
                .columns
                .iter()
                .map(|column| TargetColumn {
                    name: &column.name,
                    data_type: Cow::Borrowed(&column.data_type),
                    is_nullable: column.is_nullable,
                    required_for_insert: column.is_required_for_insert(),
                    read_only: column.is_read_only(),
                    validator: None,
                })
                .collect(),
        }
    }

    fn column(&self, name: &str) -> Option<TargetColumn<'_>> {
        self.columns()
            .into_iter()
            .find(|column| column.name == name)
    }

    fn default_order_by(&self) -> String {
        self.primary_key()
            .first()
            .map(|name| (*name).to_string())
            .or_else(|| self.columns().first().map(|column| column.name.to_string()))
            .unwrap_or_else(|| self.table_name().to_string())
    }
}

struct TargetColumn<'a> {
    name: &'a str,
    data_type: Cow<'a, str>,
    is_nullable: bool,
    required_for_insert: bool,
    read_only: bool,
    validator: Option<FieldType>,
}

pub async fn query_records(
    pool: &PgPool,
    target: &RecordTarget,
    request: TableQueryRequest,
) -> Result<Vec<Value>, (u8, String)> {
    let limit = request.limit.unwrap_or(DEFAULT_QUERY_LIMIT);
    if !(1..=MAX_QUERY_LIMIT).contains(&limit) {
        return Err(bad_request(format!(
            "Query limit must be between 1 and {MAX_QUERY_LIMIT}"
        )));
    }
    let offset = request.offset.unwrap_or(0);
    if offset < 0 {
        return Err(bad_request("Query offset cannot be negative"));
    }
    let order_by = request
        .order_by
        .unwrap_or_else(|| target.default_order_by());
    if target.column(&order_by).is_none() {
        return Err(bad_request(format!("Unknown order field: {order_by}")));
    }
    let ascending = match request.order.as_deref().unwrap_or("asc") {
        "asc" => true,
        "desc" => false,
        _ => return Err(bad_request("Query order must be `asc` or `desc`")),
    };
    validate_filters(target, &request.query)?;

    let table = target.qualified_table();
    let mut builder = QueryBuilder::<Postgres>::new("");
    if !request.query.is_empty() {
        builder.push("WITH filter AS (SELECT * FROM jsonb_to_record(");
        builder.push_bind(Json(Value::Object(request.query.clone())));
        builder.push(") AS filter (");
        push_typed_columns(&mut builder, target, &request.query);
        builder.push(")) ");
    }

    builder
        .push("SELECT row_to_json(result)::jsonb FROM (SELECT data.* FROM ")
        .push(&table)
        .push(" AS data");
    if !request.query.is_empty() {
        builder.push(" CROSS JOIN filter WHERE ");
        let mut conditions = builder.separated(" AND ");
        for field_name in request.query.keys() {
            conditions.push(format!(
                "data.{} = filter.{}",
                quote_identifier(field_name),
                quote_identifier(field_name)
            ));
        }
    }
    builder
        .push(" ORDER BY data.")
        .push(quote_identifier(&order_by))
        .push(if ascending { " ASC" } else { " DESC" });
    for key in target.primary_key() {
        if key != order_by {
            builder
                .push(", data.")
                .push(quote_identifier(key))
                .push(" ASC");
        }
    }
    builder
        .push(" LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset)
        .push(") AS result");

    let rows = builder
        .build_query_scalar::<Json<Value>>()
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

pub async fn insert_record(
    pool: &PgPool,
    target: &RecordTarget,
    data: Map<String, Value>,
) -> Result<Value, (u8, String)> {
    validate_record_values(target, &data, true)?;

    let table = target.qualified_table();
    let mut builder = QueryBuilder::<Postgres>::new("");
    if data.is_empty() {
        builder
            .push("WITH inserted AS (INSERT INTO ")
            .push(&table)
            .push(" DEFAULT VALUES RETURNING *) ");
    } else {
        builder.push("WITH input AS (SELECT * FROM jsonb_to_record(");
        builder.push_bind(Json(Value::Object(data.clone())));
        builder.push(") AS input (");
        push_typed_columns(&mut builder, target, &data);
        builder.push(")), inserted AS (INSERT INTO ");
        builder.push(&table).push(" (");
        push_record_names(&mut builder, &data);
        builder.push(") SELECT ");
        push_record_names(&mut builder, &data);
        builder.push(" FROM input RETURNING *) ");
    }
    builder.push("SELECT row_to_json(inserted)::jsonb FROM inserted");

    builder
        .build_query_scalar::<Json<Value>>()
        .fetch_one(pool)
        .await
        .map(|row| row.0)
        .map_err(database_error)
}

pub async fn update_record(
    pool: &PgPool,
    target: &RecordTarget,
    mut data: Map<String, Value>,
) -> Result<Value, (u8, String)> {
    let keys = take_primary_key(target, &mut data, "Update")?;
    if data.is_empty() {
        return Err(bad_request("Update requires at least one mutable field"));
    }
    validate_record_values(target, &data, false)?;

    let mut builder =
        QueryBuilder::<Postgres>::new("WITH input AS (SELECT * FROM jsonb_to_record(");
    builder.push_bind(Json(Value::Object(data.clone())));
    builder.push(") AS input (");
    push_typed_columns(&mut builder, target, &data);
    builder.push(")), key_input AS (SELECT * FROM jsonb_to_record(");
    builder.push_bind(Json(Value::Object(keys.clone())));
    builder.push(") AS key_input (");
    push_typed_columns(&mut builder, target, &keys);
    builder.push(")), updated AS (UPDATE ");
    builder.push(target.qualified_table()).push(" AS data SET ");
    let mut assignments = builder.separated(", ");
    for field_name in data.keys() {
        assignments.push(format!(
            "{} = input.{}",
            quote_identifier(field_name),
            quote_identifier(field_name)
        ));
    }
    builder.push(" FROM input, key_input WHERE ");
    push_key_conditions(&mut builder, &keys);
    builder.push(" RETURNING data.*) SELECT row_to_json(updated)::jsonb FROM updated");

    builder
        .build_query_scalar::<Json<Value>>()
        .fetch_optional(pool)
        .await
        .map_err(database_error)?
        .map(|row| row.0)
        .ok_or_else(|| bad_request("No record matched the supplied primary key"))
}

pub async fn delete_record(
    pool: &PgPool,
    target: &RecordTarget,
    keys: Map<String, Value>,
) -> Result<Value, (u8, String)> {
    validate_delete_keys(target, &keys)?;
    let mut builder =
        QueryBuilder::<Postgres>::new("WITH key_input AS (SELECT * FROM jsonb_to_record(");
    builder.push_bind(Json(Value::Object(keys.clone())));
    builder.push(") AS key_input (");
    push_typed_columns(&mut builder, target, &keys);
    builder.push(")) DELETE FROM ");
    builder
        .push(target.qualified_table())
        .push(" AS data USING key_input WHERE ");
    push_key_conditions(&mut builder, &keys);
    builder.push(" RETURNING row_to_json(data)::jsonb");

    builder
        .build_query_scalar::<Json<Value>>()
        .fetch_optional(pool)
        .await
        .map_err(database_error)?
        .map(|row| row.0)
        .ok_or_else(|| bad_request("No record matched the supplied primary key"))
}

fn validate_filters(
    target: &RecordTarget,
    filters: &Map<String, Value>,
) -> Result<(), (u8, String)> {
    for (field_name, value) in filters {
        if value.is_null() {
            return Err(bad_request(format!("Filter `{field_name}` cannot be null")));
        }
        let column = target
            .column(field_name)
            .ok_or_else(|| bad_request(format!("Unknown filter field: {field_name}")))?;
        if let Some(validator) = column.validator {
            validator
                .validate_value(field_name, value)
                .map_err(bad_request)?;
        }
    }
    Ok(())
}

fn validate_record_values(
    target: &RecordTarget,
    data: &Map<String, Value>,
    creating: bool,
) -> Result<(), (u8, String)> {
    for (field_name, value) in data {
        let column = target
            .column(field_name)
            .ok_or_else(|| bad_request(format!("Unknown field: {field_name}")))?;
        if column.read_only {
            return Err(bad_request(format!(
                "Field `{field_name}` is generated or read-only"
            )));
        }
        if !column.is_nullable && value.is_null() {
            return Err(bad_request(format!("Field `{field_name}` cannot be null")));
        }
        if let Some(validator) = column.validator {
            validator
                .validate_value(field_name, value)
                .map_err(bad_request)?;
        }
    }

    if creating {
        for column in target.columns() {
            if column.required_for_insert && data.get(column.name).is_none_or(Value::is_null) {
                return Err(bad_request(format!(
                    "Required field `{}` is missing or null",
                    column.name
                )));
            }
        }
    }
    Ok(())
}

fn take_primary_key(
    target: &RecordTarget,
    data: &mut Map<String, Value>,
    operation: &str,
) -> Result<Map<String, Value>, (u8, String)> {
    let primary_key = target.primary_key();
    if primary_key.is_empty() {
        return Err(bad_request(format!(
            "{operation} requires a primary key, but this table has none"
        )));
    }

    let mut keys = Map::new();
    for key in primary_key {
        let value = data.remove(key).ok_or_else(|| {
            bad_request(format!("{operation} requires primary key field `{key}`"))
        })?;
        if value.is_null() {
            return Err(bad_request(format!(
                "Primary key field `{key}` cannot be null"
            )));
        }
        if let Some(validator) = target.column(key).and_then(|column| column.validator) {
            validator.validate_value(key, &value).map_err(bad_request)?;
        }
        keys.insert(key.to_string(), value);
    }
    Ok(keys)
}

fn validate_delete_keys(
    target: &RecordTarget,
    keys: &Map<String, Value>,
) -> Result<(), (u8, String)> {
    let mut keys_copy = keys.clone();
    take_primary_key(target, &mut keys_copy, "Delete")?;
    if !keys_copy.is_empty() {
        return Err(bad_request(
            "Delete accepts only the table's primary key fields",
        ));
    }
    Ok(())
}

fn push_typed_columns(
    builder: &mut QueryBuilder<'_, Postgres>,
    target: &RecordTarget,
    data: &Map<String, Value>,
) {
    let mut columns = builder.separated(", ");
    for field_name in data.keys() {
        if let Some(column) = target.column(field_name) {
            columns.push(format!(
                "{} {}",
                quote_identifier(field_name),
                column.data_type
            ));
        }
    }
}

fn push_record_names(builder: &mut QueryBuilder<'_, Postgres>, data: &Map<String, Value>) {
    let mut columns = builder.separated(", ");
    for field_name in data.keys() {
        columns.push(quote_identifier(field_name));
    }
}

fn push_key_conditions(builder: &mut QueryBuilder<'_, Postgres>, keys: &Map<String, Value>) {
    let mut conditions = builder.separated(" AND ");
    for key in keys.keys() {
        conditions.push(format!(
            "data.{} = key_input.{}",
            quote_identifier(key),
            quote_identifier(key)
        ));
    }
}
