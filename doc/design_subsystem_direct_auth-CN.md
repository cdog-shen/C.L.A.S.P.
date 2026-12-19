# 子系统直连 + 回源鉴权改造方案

> 状态：已实施（2026-08-28；2026-12-17 完成子系统级权限、RESTful 方法与 service 中间层移除；2026-12-18 完成 Watchman 管理面独立授权，旧转发链路待下线）
> 决策记录：不做权限缓存，每次请求由子系统向 watchman 回源鉴权；
> `access_table.subsys_id` 直接关联 `subsystem_table.id`，path 不参与子系统授权；
> Watchman 管理 API 使用本地独立授权，不把自身注册为子系统

## 1. 背景与目标

现状链路：用户 → watchman（JWT 鉴权 + 权限判定）→ watchman 转发 HTTP 到子系统
（`POST /api/subsystem_call/{name}/{operate}`），子系统只校验 `Authorization: uuid
<subsys_uuid>` 确认调用方是中枢。

问题：

- watchman 是同步转发代理，其延迟/可用性叠加在每个业务请求上
- file-agent 的文件上传下载等大流量路径经代理转发，开销与稳定性都差
- 子系统对中枢的信任是裸 uuid header，无用户级语义

目标链路：用户持 JWT **直连子系统**；子系统取 JWT 向 watchman **回源鉴权**，
通过后本地执行。

原则：

- 不做权限/JWT 缓存，回源鉴权逻辑简单、无滞后
- 新旧链路并存过渡，调用方逐个迁移，最后下线转发链路
- 借此次改造收敛各 crate 已分化的 auth_middleware，统一进 share-lib

## 2. 链路对比

```
现状：
  用户 --JWT--> watchman [/api/subsystem_call] --uuid--> 子系统
                (JwtAuth + PermissionCheck)      (只验 uuid)

目标：
  用户 --JWT--> 子系统 --回源 verify(JWT, 子系统身份, method)--> watchman [/api/auth/verify]
                (share-lib 鉴权中间件)                     (复用现有鉴权逻辑)
```

## 3. watchman 侧：`POST /api/auth/verify`（v5，2026-12-18 管理面独立授权）

> 子系统**原样转发用户 JWT** 作为 Authorization header，watchman 由 JwtAuth 验签；
> handler 校验子系统 name+uuid，并直接用子系统 ID 与请求 method 做权限判定。
> Watchman 管理 API 使用独立的本地授权，不经过 `/auth/verify` 或子系统权限链。

### 接口定义

- 请求方身份：子系统将**用户的 JWT** 原样放入 `Authorization: Bearer <jwt>` header
  转发；端点挂在 `/api` scope 内，由 `JwtAuth` 中间件完成用户身份验证
  （uid 注入 extensions）；该端点不挂载权限中间件
- 请求体：

```json
{
  "subsys_name": "cmdb",
  "subsys_uuid": "<子系统 uuid>",
  "method": "POST"
}
```

  旧版 `path` 字段可以继续携带以保持滚动升级兼容，但不参与权限判定。
- handler 逻辑：清洗三个必填字段 → 从 extensions 取 uid（JwtAuth 已验）→
  `authenticate_subsys` 校验 subsys_name 对应已启用子系统且 uuid 匹配（不符 401）→
  直接取 `subsys.id`，按用户所属启用组对该子系统的最高权限与 method 判定（无权限 403）
- 响应（MailMan 体系）：
  - 通过：`200 {code:200, key:"...", data:{"uid": 1, "username": "...", "permission": 2}}`
  - JWT 无效/过期/不在 token 表：`401`（JwtAuth）；uuid 与 name 不匹配：`401`
  - 用户对该子系统无权限：`403`

### 实现要点

- `authenticate` 负责 token 认证；`authenticate_subsys` 负责 name+uuid 匹配；`verify`
  直接使用 `subsys.id` 做子系统级授权。
- **Watchman 管理面**：`/api` scope 统一由 `JwtAuth` 验证本地用户 token；用户、用户组、
  权限、子系统、reload 与 webhook 管理资源另外挂载 `WatchmanPermissionCheck`，仅允许
  启用的 `admin` 用户组成员。该链路只查询用户、token 与用户组表，不查询
  `subsystem_table` 或 `access_table`，禁用或删除任何子系统都不会阻断管理 API。
- **旧代理**：仅从 `/api/subsystem_call/{name}` 提取目标子系统名称并挂载
  `PermissionCheck`，不再做 path → service 匹配，也不再回退到 `watchman` 资源。
  旧代理自身仍接收 POST，但转发时按 operation 映射：query/get/list/inspect/check
  转为 GET 查询参数，update 转为 PATCH，delete 转为 DELETE，其他操作保持 POST。
- **子系统权限粒度**：一条 `access_table` 记录通过 `subsys_id` 表示某用户组对某子系统的权限。
  用户属于多个组时取最高权限；2=读写，1=只读（仅 GET），0=无权限。
  POST/PUT/PATCH/DELETE 均要求读写权限。OPTIONS 仅用于 CORS 预检。
- `service_table`、`service_point` 与 `relate_service_id` 已移除，不再创建中间 service。
- 2026-12-17 migration 优先保留原子系统绑定，再按名称与旧代理路径匹配；无法匹配的
  旧权限保留为停用的 `legacy_service_*` 占位子系统，由运维后续调整。2026-12-18
  后续 migration 清理此前创建的内置 `watchman` 子系统及其权限记录；down migration
  可恢复内置记录与 admin 管理权限，更早的 down migration 可恢复旧表结构，但旧 service ID
  与 path 粒度不保证原样恢复。
- 子系统读接口使用 GET，更新使用 PATCH，删除使用 DELETE；创建与有副作用的动作使用 POST。

### 配套：子系统注册辅助端点

每个子系统提供 `GET /api/manage/register_help`（需鉴权，响应含 subsys_uuid），
返回按 watchman `POST /api/subsystem`（new_subsys）所需字段预填的注册 JSON
（subsys_name/url/token/is_enable），供运维部署时直接取用。

## 4. 子系统侧：share-lib 统一鉴权中间件

各 crate 的 auth_middleware 已分化（uuid 校验细节各异），本次收敛为 share-lib
单一实现（feature `web` + `http`），替换各 crate 本地文件：

中间件逻辑（`crates/share-lib/src/middleware/user_auth.rs`，新增）：

1. OPTIONS 预检放行；探活、版本与非 individual 模式的 refresh_master 路由在中间件外注册
2. 取 `Authorization` header：
   - `Bearer <jwt>`（新链路，用户直连）→ 将用户 JWT **原样**作为 Authorization
     转发给 watchman verify，body 携带 `{subsys_name, subsys_uuid, method}` 自证子系统身份；
     watchman 返回最终允许/拒绝结果，通过后子系统把 `uid` 写入 request extensions 放行
   - `uuid <subsys_uuid>`（旧链路，watchman 转发）→ 按各 crate 现有逻辑
     校验本机 subsys_uuid 放行（过渡期保留，下线时删除该分支）
3. 失败按 MailMan 体系返回 401/403；回源网络失败/超时 → 503

配置：watchman 地址复用现有 `master_addr`/`master_port`（refresh_master 同款配置，
无需新增配置项）；`UserAuthConfig` 另需 `subsys_name`（取 `register_name`）用于回源自证；
http_client 全局超时连接 3s/整体 5s，超时按 503 处理。

各 crate 接入点：

| crate | 现状 | 改动 |
|---|---|---|
| cmdb / cloud-api / jc-commander / yell | uuid 校验中间件已挂载 | 换 share-lib 中间件 |
| file-agent | 中间件被注释（无鉴权） | 借机启用 share-lib 中间件 |
| watchman | JwtAuth + WatchmanPermissionCheck / PermissionCheck | 管理面使用本地 admin 组；旧代理按目标子系统授权 |

## 5. 服务发现（用户如何拿到子系统 URL）

- watchman 的 subsys 注册表已有各子系统 `url` 字段（refresh_master 注册时上报）
- MVP：调用方登录后通过 watchman 现有子系统查询接口获取子系统 URL 清单，
  之后直连；前端侧实现不在本方案范围

## 6. 迁移步骤（分阶段，每阶段可独立部署）

1. ✅ **watchman**（已完成）：抽取 `auth_service::verify` + 新增 `/api/auth/verify` 接口；
   存量行为不变
2. ✅ **share-lib**（已完成）：新增统一鉴权中间件（Bearer 回源 + uuid 旧分支），
   见 `crates/share-lib/src/middleware/user_auth.rs`
3. ✅ **子系统逐个接入**（已完成）：cmdb / cloud-api / jc-commander / yell / file-agent
   均已换用 share-lib 中间件并接入 `individual` feature，file-agent 借机启用鉴权；
   新旧链路并存
4. ✅ **调用方切换直连**（已完成）：前端与 Worker CMDB 客户端直连子系统 URL；
   读取、更新、删除分别使用 GET、PATCH、DELETE
5. ⬜ **下线旧链路**（待办）：删除 watchman `subsystem_call` 转发与子系统 uuid 分支
   （本方案不含，待迁移完成后另行立项）

## 7. 风险与权衡（如实记录）

- **watchman 仍是可用性要害**：回源鉴权意味着 watchman 宕机时所有直连请求
  鉴权失败。相比转发模式的收益是：少一跳转发开销、大流量不过代理、职责清晰；
  但单点依赖未消除（已决策接受，后续如需可再加短 TTL 缓存）
- **verify QPS**：等于全系统业务 QPS。watchman 侧 verify 需要查询 token、子系统、
  用户组与权限链，需关注 PG 连接池容量
- **权限粒度**：当前为子系统级；path 不参与直连授权，不提供表级、路由级、行级权限
- **回源通道安全**：verify 接口依赖 subsys_uuid 保密；uuid 泄露 = 可伪造中枢。
  后续可考虑子系统与 watchman 间 mTLS 或密钥轮换，本期不做
- **token 撤销实时性**：回源模式天然支持（token 表删除即生效），优于缓存方案

## 8. 条件编译：`individual` 独立运行模式

每个子系统 crate 增加 feature `individual`（默认关闭）：

```sh
cargo build -p cmdb-diesel-orm                         # Diesel 默认：回源鉴权，依赖 watchman
cargo build -p cmdb-diesel-orm --features individual   # Diesel 独立模式：无需 watchman
cargo build -p cmdb-sqlx-dyn                           # SQLx 默认：回源鉴权，依赖 watchman
cargo build -p cmdb-sqlx-dyn --features individual     # SQLx 独立模式：无需 watchman
```

语义：

- **individual 开启**：子系统编译为可脱离 watchman 独立运行的形态，认证方式回退为
  当前的 uuid 认证（`Authorization: uuid <subsys_uuid>` 与本机配置比对），
  回源鉴权代码**编译期裁掉**，运行时不需要 watchman 地址配置
- **individual 关闭（默认）**：回源鉴权（本方案主链路），过渡期同时保留 uuid 分支

实现要点：

- feature 传递链：子系统 crate 定义 `individual = ["share-lib/individual"]`，
  share-lib 的鉴权中间件内部按 `#[cfg(feature = "individual")]` 裁剪分支
  （回源分支 / uuid 分支二选一编译）
- `refresh_master` 端点与主关注册逻辑在 individual 模式下无意义，
  `config/app.rs` 中对应路由同样用 cfg 门控裁掉
- 配置：`individual` 模式下 `master_addr`/`master_port` 允许缺省（config 加载
  对这两个字段在该 feature 下放行）
- CI/验证矩阵：每个子系统 crate 都要覆盖 `--features individual` 与默认两种组合的
  `cargo check`（根 Makefile 或 build 脚本增加 `check --workspace --features individual`
  的等价命令；注意 workspace 级 feature 需用 `-p` 逐 crate 指定）
- docker-compose：后续可为需要的子系统增加 individual 构建 profile（本期不做）

## 9. 工作量预估

| 项 | 范围 | 量级 |
|---|---|---|
| watchman verify 接口 | auth_service 抽取 + 1 端点 + 路由 | 小 |
| share-lib 鉴权中间件 | 新模块（Transform/Service 样板 + 回源调用 + cfg 双分支） | 中 |
| 5 个子系统接入 | 换中间件 + individual feature 接线 + 配置 + 回归 | 中（重复性） |
| 文档/规范同步 | 骨架规范、AGENTS.md 链路描述 | 小 |

## 10. 实施偏差记录（实施时补充，与上文设计稿的差异如实记录）

- **verify 路由的当前挂法（后续修订）**：`/api/auth/verify` 现在注册在 `/api` scope
  内的 `/auth` 子 scope 中（见 `crates/watchman/src/config/app.rs`）。scope 级 `JwtAuth`
  验证用户 Bearer JWT 并注入 uid；该端点不挂载权限中间件，由 handler 校验子系统
  name/uuid，并按子系统 ID 与 body 中的 method 鉴权。早期“独立挂在 `/api` scope 之前、
  自带 uuid 调用方认证”的实施记录已被此方案取代。
- **auth_service 拆分粒度**：`authenticate` 负责 token 认证；`authorize_watchman`
  负责本地 admin 组授权；`authorize_proxy` 负责旧代理的目标子系统授权；`verify`
  直接使用子系统 ID。子系统用户组权限查询和 method 判定由共用 helper 完成，
  子系统中间件不再重复推导读写权限。
- **http_client 增强**：为回源调用新增全局超时（连接 3s / 整体 5s，防对端挂起拖垮
  线程）与 `post_json_with_status`（返回 `(状态码, 响应体)`）；ureq 的"非 2xx 转 Error"
  已关闭（`http_status_as_error(false)`），状态码改由中间件分流：回源 401/403 原样映射，
  其余非 2xx、网络失败/超时一律 503。
- **回源调用的线程模型**：ureq 为同步阻塞实现，中间件内经 `actix_web::web::block`
  丢到 blocking 线程池执行，避免卡住 actix worker。
- **错误文案统一化**：中间件短路返回的 MailManErr 文案为统一英文（如
  "missing or invalid authorization header"、"subsystem uuid mismatch"、
  "token invalid or expired"、"permission denied by master"、
  "master verify unavailable: ..."），与各 crate 原分散文案不同；wire 格式保持
  MailManErr 序列化 JSON，与各 crate 原中间件一致。
- **feature 接线细节**：share-lib 侧 `individual = ["web"]`；子系统侧
  `individual = ["share-lib/individual"]`；非 individual 且未开 `http` feature 时
  `compile_error!` 直接拒绝编译。`individual` 模式下 `UserAuthConfig` 的
  `master_addr`/`master_port` 字段编译期裁掉、不参与中间件构造；各 crate config 加载
  对这两个配置项的读取未统一做 cfg 门控（存量仍按模板原样读取）。
- **file-agent 启用鉴权**：原先中间件整体注释（无鉴权裸奔），本次接入 share-lib
  中间件后启用，属设计内项的落实。
- **refresh_master 路由统一**：cloud-api / jc-commander 已从 `/api/refresh_master`
  迁至 `/api/manage/refresh_master`，与 cmdb / yell / file-agent 一致；该公开路由注册在
  UserAuth 外，同组的 register_help 仍在受保护 scope 内。
