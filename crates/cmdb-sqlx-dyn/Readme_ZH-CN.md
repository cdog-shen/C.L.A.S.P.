# cmdb-sqlx-dyn

使用 Actix Web、SQLx 和 PostgreSQL 的动态 CMDB 子系统。支持受控动态模型、显式运行时 migration、实时发现数据库表，以及对已激活模型和已发现表的通用 CRUD；不开放任意 SQL，也不会在启动时自动执行 migration。

## 分层结构

调用方向固定为：

```text
config/app.rs 路由 → api → service → model 或 share-lib
```

- `main.rs` 负责配置、日志、SQLx `PgPool` 和 Actix Web 启动链。
- `api/` 只提取 HTTP 输入并映射 service 响应。
- `service/` 负责业务编排、事务和 MailMan 错误转换。
- `model/` 独占 SQLx 查询，不使用 Diesel，也不生成 `schema.rs`。
- `model/definition.rs` 校验模型并生成受控 DDL；`catalog.rs` 管理模型元数据；`discovery.rs` 实时读取数据库表结构；`migration.rs` 管理运行时 migration；`record.rs` 构造动态 DML。

## 固定 migration

元数据位于 `cmdb_meta`，动态业务表统一位于 `cmdb_data`。首次部署时，从本 crate 目录使用匹配 SQLx 0.8.6 的 `sqlx-cli` 手工执行：

```sh
DATABASE_URL='postgres://postgres:password@localhost:5432/cmdb_sqlx_dyn?sslmode=disable' \
  sqlx migrate run --source migrations
```

固定 migration 使用 SQLx reversible migration 的 `*.up.sql` / `*.down.sql` 文件对。`sqlx migrate revert` 会删除元数据以及 `cmdb_data` 下的全部动态表，只能在确认数据可丢弃时手工执行。

服务启动、配置热重载均不会自动执行固定 migration 或运行时 migration。数据库账号只需拥有 `cmdb_meta`、`cmdb_data` 所需权限，不应使用 PostgreSQL superuser。

## 动态模型

MVP 支持 `text`、`integer`、`bigint`、`double_precision`、`boolean`、`jsonb`、`uuid`、`timestamptz` 类型。表名和字段名使用 snake_case，表名必须以 `_table` 结尾。每张表自动包含 BIGINT 自增主键 `id`，输入记录不能自行指定或修改它。

创建模型只会写入定义并生成 `pending` migration，不会立即建表：

```http
POST /api/model
Content-Type: application/json

{
  "table": "asset_table",
  "fields": [
    {"name": "name", "type": "text", "required": true},
    {"name": "amount", "type": "integer"},
    {"name": "tags", "type": "jsonb"}
  ]
}
```

响应包含 `migration_id`、`up_sql` 和 `down_sql`。确认预览后显式执行：

```http
POST /api/migration/1/apply
```

apply 成功后才可访问该模型的数据。DDL、模型激活版本和 migration 状态在同一事务内提交，并通过 PostgreSQL advisory lock 串行化。失败时事务回滚，migration 标记为 `failed`；查看失败原因并排除问题后，可以对同一个 ID 再次调用 apply。存在 `pending` 或 `failed` migration 时，不能为同一模型创建另一份变更。

模型变更目前只允许追加 nullable 字段，请求必须携带包含原有字段和新字段的完整定义：

```http
POST /api/model/asset_table/migration
Content-Type: application/json

{
  "table": "asset_table",
  "fields": [
    {"name": "name", "type": "text", "required": true},
    {"name": "amount", "type": "integer"},
    {"name": "tags", "type": "jsonb"},
    {"name": "comment", "type": "text"}
  ]
}
```

随后对响应中的新 migration ID 调用 apply。删表、删列、字段改名、类型修改、必填化、任意默认值 SQL 和自动 rollback 均不在本期范围内；down SQL 仅用于审计和后续人工恢复。

## 模型与 migration 接口

- `GET /api/model`：列出模型、激活版本和待执行 migration。
- `POST /api/model`：创建 `draft` 模型及建表 migration。
- `GET /api/model/{table}`：查询模型定义及 migration 历史。
- `POST /api/model/{table}/migration`：创建 additive 变更。
- `GET /api/migration?table=asset_table&status=pending`：按模型或状态查询历史。
- `GET /api/migration/{id}`：查看定义快照、up/down SQL、状态和失败原因。
- `POST /api/migration/{id}/apply`：执行或重试 migration。

## 实时表发现与接入

- `GET /api/discovery/table`：列出当前数据库中可接入的表；可选 `?schema=external_app` 过滤。
- `GET /api/discovery/table/{schema}/{table}`：读取一张表的实时结构。

发现层在每次请求时读取 PostgreSQL `pg_catalog`，无需注册、同步任务或 migration。服务启动后新建的表也会立即可见，返回 schema、列类型、空值约束、默认值、identity/generated 属性及主键。

范围包括普通基表和分区表，排除 `pg_catalog`、`information_schema`、临时/TOAST schema、`cmdb_meta`，以及 Diesel/SQLx 的内部 migration 记录表。视图不作为可写表接入。当前只发现 `db_str` 所连接的**单个数据库**，不跨数据库查询。

## 动态 CRUD

以下接口沿用 Diesel 版的四个路径，支持两种目标：

- 不传 `schema`：访问 `cmdb_data` 中已注册且激活的动态模型，保持原协议兼容。
- 传入 `schema`：直接访问该 schema 下实时发现的表，无需注册模型，例如 `"schema":"external_app","table":"account"`。

未知字段、错误类型和非法标识符返回 400，不会静默丢弃。查询支持等值过滤、分页和单字段排序。`limit` 默认 100、最大 1000，`offset` 默认 0；`order_by` 默认使用首个主键列，没有主键时使用首列，`order` 可选 `asc`/`desc`；过滤对象 `query` 需 JSON 编码后放入查询参数：

```http
GET /api/table/query?table=asset_table&query=%7B%22name%22%3A%22server-a%22%7D&limit=100&offset=0&order_by=id&order=asc
```

新增记录：

```http
POST /api/table/new
Content-Type: application/json

{
  "table": "asset_table",
  "new": {"name": "server-a", "amount": 2, "tags": ["prod"]}
}
```

按 ID 更新一行，`id` 不会被作为普通字段更新：

```http
PATCH /api/table/update
Content-Type: application/json

{
  "table": "asset_table",
  "update": {"id": 1, "amount": 3}
}
```

按 ID 删除一行：

```http
DELETE /api/table/delete
Content-Type: application/json

{
  "table": "asset_table",
  "delete": {"id": 1}
}
```

外部表按真实主键更新和删除，主键字段放在 `update` / `delete` 对象中，支持文本等非整数主键及复合主键；没有主键的表只允许插入和查询，拒绝更新和删除。identity/generated 列只读，其他默认值列可省略，PostgreSQL 负责实际类型转换。

```http
PATCH /api/table/update
Content-Type: application/json

{
  "schema": "external_app",
  "table": "membership",
  "update": {"account_code": "acct-1", "role": "admin", "note": "updated"}
}
```

动态 SQL 的 schema、表名、列名和类型只来自模型元数据或实时 catalog，记录值和过滤值全部使用 SQLx 参数绑定。发现层不会暴露 `cmdb_meta`，但仍不提供复杂条件、关联查询、聚合、批量写或任意 SQL 执行。

## 系统接口

- `GET|POST /api/hey`：公开存活探针，直接注册在 UserAuth 外。
- `GET /api/hey/db`：公开数据库就绪探针；成功返回 200，PostgreSQL 不可用时返回通用 503。
- `GET /api/version`：公开返回 `MailManOk`，`data` 包含 `{version, type, mode}`；版本在编译期来自本 crate 的 `package.version`。
- `POST /api/reload`：重载 `cmdb_sqlx_dyn.toml`，需要鉴权。
- `POST /api/manage/refresh_master`：刷新 watchman 注册，`individual` 构建不包含此接口。
- `GET /api/manage/register_help`：生成 watchman 注册输入，`individual` 构建不包含此接口，需要鉴权。

## 配置与鉴权

服务监听 **9006** 端口，以 `cmdb-sqlx-dyn` 为名注册到 watchman。启动前将 `cmdb_sqlx_dyn.template.toml` 复制为进程工作目录下的 `cmdb_sqlx_dyn.toml` 并修改配置。SQLx 连接池采用延迟连接，模板显式使用 `sslmode=disable`。

默认模式使用 watchman Bearer 回源鉴权。`access_table.subsys_id` 直接关联 `subsystem_table.id`，watchman 检查用户所属组对本子系统 ID 的最高权限与请求 Method：GET 需要只读或读写权限，POST/PATCH/DELETE 需要读写权限。service 中间层和 `relate_service_id` 已通过 migration 移除；升级时需执行对应迁移。`individual` 模式使用 `Authorization: uuid <subsys_uuid>`。

**权限边界：**watchman 不读取 path 或 body 中的 schema/表名，权限粒度为整个子系统。拥有本子系统读写权限的用户可以 CRUD 所有可发现表，当前没有表级、行级或列级权限。数据库账号必须只授予目标业务 schema 的必要权限，不能使用 superuser；发现功能本身不会扩大 PostgreSQL 权限。

## 检查

本期不新增测试代码。提交前执行：

```sh
cargo check -p cmdb-sqlx-dyn
cargo check -p cmdb-sqlx-dyn --features individual
build/fmt_all_ws.sh -- --check
build/check_all_ws.sh
build/clippy_all_ws.sh
```

功能验收使用真实 PostgreSQL 和 HTTP 请求，依次覆盖模型创建、显式 apply、CRUD、additive 变更、失败回滚/重试、鉴权和注入防护。
