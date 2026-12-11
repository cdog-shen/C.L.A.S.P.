# Job Center Commander

Commander exposes REST/MailMan APIs and owns node registration, tag-based dispatch, cron scheduling, and run aggregation. Internal task, node-event, and result messages use JSON-RPC 2.0.

`selector` filters platform, all/any tags, and explicit node IDs. `single` chooses one eligible node by capacity/load with round-robin; `multiple` selects N or all matching nodes. Matching happens in the application layer. RabbitMQ direct exchanges provide persistent per-node transport only.

Every dispatch has a parent UUID and every selected node has a child run UUID. Persistent task reports are acknowledged after DB commit and aggregated idempotently. A single-run parent copies its child result; a multi-run parent finishes after all children and fails if any child fails. Cron firings never overwrite earlier execution history.

Database migrations are manual. See `doc/jc-commander/api/openapi/openapi.yaml` for request schemas.
