DROP INDEX IF EXISTS idx_job_log_platform;
DROP INDEX IF EXISTS idx_job_log_cron_id;
DROP INDEX IF EXISTS idx_job_log_parent_id;

ALTER TABLE job_log
    DROP COLUMN execution_timeout_ms,
    DROP COLUMN expected_count,
    DROP COLUMN dispatch_config,
    DROP COLUMN platform,
    DROP COLUMN interpreter,
    DROP COLUMN cron_id,
    DROP COLUMN parent_id;

ALTER TABLE cron_job
    DROP COLUMN execution_timeout_ms,
    DROP COLUMN node_count,
    DROP COLUMN dispatch_mode,
    DROP COLUMN selector,
    DROP COLUMN interpreter;

DROP TABLE IF EXISTS worker_node;
