use std::collections::BTreeMap;

use serde::Serialize;
use sqlx::{PgPool, Postgres, QueryBuilder, Row, postgres::PgRow};

use super::error::{bad_request, database_error};

const DISCOVERY_SELECT: &str = r#"
SELECT
    n.nspname AS schema_name,
    c.relname AS table_name,
    a.attname AS column_name,
    pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
    NOT a.attnotnull AS is_nullable,
    a.atthasdef AS has_default,
    a.attidentity <> '' AS is_identity,
    a.attgenerated <> '' AS is_generated,
    pk.primary_key_position,
    a.attnum AS ordinal_position
FROM pg_catalog.pg_attribute a
JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
LEFT JOIN LATERAL (
    SELECT key_column.ordinal_position AS primary_key_position
    FROM pg_catalog.pg_constraint constraint_definition
    CROSS JOIN LATERAL unnest(constraint_definition.conkey) WITH ORDINALITY
        AS key_column(attnum, ordinal_position)
    WHERE constraint_definition.conrelid = c.oid
        AND constraint_definition.contype = 'p'
        AND key_column.attnum = a.attnum
) pk ON TRUE
WHERE c.relkind IN ('r', 'p')
    AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'cmdb_meta')
    AND n.nspname !~ '^pg_(toast|temp|toast_temp)'
    AND NOT (
        n.nspname = 'public'
        AND c.relname IN ('__diesel_schema_migrations', '_sqlx_migrations')
    )
    AND a.attnum > 0
    AND NOT a.attisdropped
"#;

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveryColumn {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub has_default: bool,
    pub is_identity: bool,
    pub is_generated: bool,
    pub primary_key_position: Option<i64>,
}

impl DiscoveryColumn {
    pub fn is_read_only(&self) -> bool {
        self.is_identity || self.is_generated
    }

    pub fn is_required_for_insert(&self) -> bool {
        !self.is_nullable && !self.has_default && !self.is_read_only()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredTable {
    pub schema_name: String,
    pub table_name: String,
    pub qualified_name: String,
    pub primary_key: Vec<String>,
    pub columns: Vec<DiscoveryColumn>,
}

pub async fn list_tables(
    pool: &PgPool,
    schema_name: Option<&str>,
) -> Result<Vec<DiscoveredTable>, (u8, String)> {
    if let Some(schema_name) = schema_name {
        validate_identifier(schema_name, "Schema")?;
    }

    let mut builder = QueryBuilder::<Postgres>::new(DISCOVERY_SELECT);
    if let Some(schema_name) = schema_name {
        builder.push(" AND n.nspname = ").push_bind(schema_name);
    }
    builder.push(" ORDER BY n.nspname, c.relname, a.attnum");
    let rows = builder
        .build()
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
    rows_to_tables(rows)
}

pub async fn get_table(
    pool: &PgPool,
    schema_name: &str,
    table_name: &str,
) -> Result<Option<DiscoveredTable>, (u8, String)> {
    validate_identifier(schema_name, "Schema")?;
    validate_identifier(table_name, "Table")?;

    let sql = format!("{DISCOVERY_SELECT} AND n.nspname = $1 AND c.relname = $2 ORDER BY a.attnum");
    let rows = sqlx::query(&sql)
        .bind(schema_name)
        .bind(table_name)
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
    Ok(rows_to_tables(rows)?.into_iter().next())
}

pub fn validate_identifier(name: &str, kind: &str) -> Result<(), (u8, String)> {
    if name.is_empty() || name.len() > 63 || name.contains('\0') {
        return Err(bad_request(format!(
            "{kind} name must contain between 1 and 63 bytes and cannot contain NUL"
        )));
    }
    Ok(())
}

fn rows_to_tables(rows: Vec<PgRow>) -> Result<Vec<DiscoveredTable>, (u8, String)> {
    let mut tables = BTreeMap::<(String, String), DiscoveredTable>::new();
    let mut primary_keys = BTreeMap::<(String, String), Vec<(i64, String)>>::new();

    for row in rows {
        let schema_name: String = row.try_get("schema_name").map_err(database_error)?;
        let table_name: String = row.try_get("table_name").map_err(database_error)?;
        let column = DiscoveryColumn {
            name: row.try_get("column_name").map_err(database_error)?,
            data_type: row.try_get("data_type").map_err(database_error)?,
            is_nullable: row.try_get("is_nullable").map_err(database_error)?,
            has_default: row.try_get("has_default").map_err(database_error)?,
            is_identity: row.try_get("is_identity").map_err(database_error)?,
            is_generated: row.try_get("is_generated").map_err(database_error)?,
            primary_key_position: row
                .try_get("primary_key_position")
                .map_err(database_error)?,
        };
        let key = (schema_name.clone(), table_name.clone());
        tables
            .entry(key.clone())
            .or_insert_with(|| DiscoveredTable {
                schema_name,
                table_name,
                qualified_name: format!("{}.{}", key.0, key.1),
                primary_key: vec![],
                columns: vec![],
            })
            .columns
            .push(column.clone());
        if let Some(position) = column.primary_key_position {
            primary_keys
                .entry(key)
                .or_default()
                .push((position, column.name));
        }
    }

    for (key, mut columns) in primary_keys {
        columns.sort_by_key(|(position, _)| *position);
        if let Some(table) = tables.get_mut(&key) {
            table.primary_key = columns.into_iter().map(|(_, name)| name).collect();
        }
    }
    Ok(tables.into_values().collect())
}
