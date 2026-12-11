CREATE TABLE worker_node (
    node_id VARCHAR(255) PRIMARY KEY,
    hostname VARCHAR(255) NOT NULL,
    platform VARCHAR(16) NOT NULL CHECK (platform IN ('unix', 'nt')),
    tags JSONB NOT NULL,
    interpreters JSONB NOT NULL,
    capacity INTEGER NOT NULL CHECK (capacity >= 0),
    active INTEGER NOT NULL CHECK (active >= 0),
    generation BIGINT NOT NULL,
    state VARCHAR(32) NOT NULL,
    last_heartbeat TIMESTAMP NOT NULL,
    update_time TIMESTAMP NOT NULL
);

CREATE INDEX idx_worker_node_state ON worker_node (state);

ALTER TABLE cron_job
    ADD COLUMN interpreter VARCHAR(255) NOT NULL DEFAULT 'default',
    ADD COLUMN selector JSONB NOT NULL DEFAULT '{}',
    ADD COLUMN dispatch_mode VARCHAR(16) NOT NULL DEFAULT 'single'
        CHECK (dispatch_mode IN ('single', 'multiple')),
    ADD COLUMN node_count BIGINT CHECK (node_count IS NULL OR node_count >= 1),
    ADD COLUMN execution_timeout_ms BIGINT NOT NULL DEFAULT 30000
        CHECK (execution_timeout_ms > 0);

ALTER TABLE job_log
    ADD COLUMN parent_id VARCHAR(255),
    ADD COLUMN cron_id VARCHAR(255),
    ADD COLUMN interpreter VARCHAR(255) NOT NULL DEFAULT 'default',
    ADD COLUMN platform VARCHAR(16) CHECK (platform IS NULL OR platform IN ('unix', 'nt')),
    ADD COLUMN dispatch_config JSONB NOT NULL DEFAULT '{}',
    ADD COLUMN expected_count INTEGER NOT NULL DEFAULT 1 CHECK (expected_count >= 1),
    ADD COLUMN execution_timeout_ms BIGINT NOT NULL DEFAULT 30000
        CHECK (execution_timeout_ms > 0);

UPDATE job_log SET cron_id = id WHERE exec_type = 'cron';

CREATE INDEX idx_job_log_parent_id ON job_log (parent_id);
CREATE INDEX idx_job_log_cron_id ON job_log (cron_id);
CREATE INDEX idx_job_log_platform ON job_log (platform);
