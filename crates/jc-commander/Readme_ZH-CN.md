# Job Center Commander

Commander 提供外部 REST/MailMan API、节点注册表、标签调度、cron 时间轮和任务结果聚合。内部任务、节点事件和执行结果统一使用 JSON-RPC 2.0。

## 分发

请求通过 `selector` 限制 platform、tags_all、tags_any 和 node_ids，通过 `interpreter` 选择命名环境：

- `dispatch.mode = "single"`：按可用容量、active 和轮询选择一个节点。
- `dispatch.mode = "multiple"`：选择前 N 个匹配节点；省略 node_count 时选择全部当前匹配节点。
- 无匹配或数量不足返回 503，不自动迁移或降级。

RabbitMQ direct exchange 只负责把任务可靠发送到每节点 sync/async 队列。标签匹配和节点选择在 commander 应用层完成。

## 结果与日志

每次分发有一个 dispatch UUID，每个目标节点有一个 run UUID。Worker 的 started/final report 通过持久化 MQ 返回；commander 在 DB 事务成功后 ack，并幂等聚合：

- single 父结果复制唯一子结果。
- multiple 等全部节点终态后聚合，任一失败则父任务失败。
- 可按 `id`、`parent_id`、`cron_id`、`worker` 和 `platform` 查询。

sync 等待父 dispatch，multiple 等所有节点；wait timeout 返回 504，不代表执行已停止。execution timeout 由 Worker 用于硬终止。

Cron 每次触发生成新的 dispatch/run，不再覆盖调度定义对应的旧日志。数据库迁移必须手工执行。

## 请求示例

```json
{
  "script": "business_LightHouseCheck",
  "params": {},
  "interpreter": "default",
  "selector": {"platform": "unix", "tags_all": ["lighthouse"]},
  "dispatch": {"mode": "single"},
  "execution_timeout_ms": 300000,
  "wait_timeout_ms": 310000
}
```

检查：`cargo check -p jc-commander`，以及 `cargo test -p jc-commander --test dispatch_selector --test dispatch_aggregate`。
