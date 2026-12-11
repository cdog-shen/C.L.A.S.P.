// @generated automatically by Diesel CLI.

diesel::table! {
    cron_job (id) {
        #[max_length = 255]
        id -> Varchar,
        #[max_length = 255]
        script -> Varchar,
        frequency -> Int8,
        times -> Int8,
        params -> Jsonb,
        #[max_length = 255]
        comment -> Varchar,
        is_enable -> Bool,
        launch_at -> Timestamp,
        update_time -> Timestamp,
        #[max_length = 255]
        interpreter -> Varchar,
        selector -> Jsonb,
        #[max_length = 16]
        dispatch_mode -> Varchar,
        node_count -> Nullable<Int8>,
        execution_timeout_ms -> Int8,
    }
}

diesel::table! {
    job_log (id) {
        #[max_length = 255]
        id -> Varchar,
        #[max_length = 255]
        script -> Varchar,
        #[max_length = 255]
        exec_type -> Varchar,
        #[max_length = 255]
        commander -> Varchar,
        #[max_length = 255]
        worker -> Varchar,
        status -> Int2,
        params -> Jsonb,
        result -> Text,
        #[max_length = 255]
        finish_time -> VarChar,
        update_time -> Timestamp,
        #[max_length = 255]
        comment -> Varchar,
        #[max_length = 255]
        parent_id -> Nullable<Varchar>,
        #[max_length = 255]
        cron_id -> Nullable<Varchar>,
        #[max_length = 255]
        interpreter -> Varchar,
        #[max_length = 16]
        platform -> Nullable<Varchar>,
        dispatch_config -> Jsonb,
        expected_count -> Int4,
        execution_timeout_ms -> Int8,
    }
}

diesel::table! {
    worker_node (node_id) {
        #[max_length = 255]
        node_id -> Varchar,
        #[max_length = 255]
        hostname -> Varchar,
        #[max_length = 16]
        platform -> Varchar,
        tags -> Jsonb,
        interpreters -> Jsonb,
        capacity -> Int4,
        active -> Int4,
        generation -> Int8,
        #[max_length = 32]
        state -> Varchar,
        last_heartbeat -> Timestamp,
        update_time -> Timestamp,
        #[max_length = 512]
        management_url -> Varchar,
    }
}

diesel::allow_tables_to_appear_in_same_query!(cron_job, job_log, worker_node,);
