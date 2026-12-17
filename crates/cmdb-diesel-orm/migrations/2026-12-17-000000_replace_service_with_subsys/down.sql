-- 恢复旧表结构；service ID 与已移除的 path 权限粒度不保证原样恢复。
BEGIN;

CREATE TABLE service_table (
    id SERIAL PRIMARY KEY CHECK (id >= 0),
    service_name VARCHAR(255) NOT NULL UNIQUE,
    nick_name VARCHAR(255) NOT NULL,
    service_point VARCHAR(255) NOT NULL,
    is_enable BOOLEAN NOT NULL,
    update_time TIMESTAMP NOT NULL
);

CREATE INDEX service_table_service_name_idx ON service_table (service_name);
CREATE INDEX service_table_service_point_idx ON service_table (service_point);

ALTER TABLE subsystem_table
    ADD COLUMN relate_service_id INTEGER;

ALTER TABLE access_table
    ADD COLUMN service_id INTEGER;

INSERT INTO service_table (
    id,
    service_name,
    nick_name,
    service_point,
    is_enable,
    update_time
)
VALUES
    (1, 'user', '用户服务', '/api/user', true, '2024-12-01 00:00:00'),
    (2, 'group', '用户组控制', '/api/group', true, '2024-12-01 00:00:00'),
    (3, 'service', '服务控制', '/api/service', true, '2024-12-01 00:00:00'),
    (4, 'access', '权限控制', '/api/access', true, '2024-12-01 00:00:00'),
    (5, 'subsys', '子系统控制', '/api/subsystem', true, '2024-12-01 00:00:00');

INSERT INTO service_table (
    id,
    service_name,
    nick_name,
    service_point,
    is_enable,
    update_time
)
SELECT
    1000 + subsys.id,
    CASE
        WHEN subsys.subsys_name IN ('user', 'group', 'service', 'access', 'subsys')
            THEN 'subsys_' || subsys.id || '_' || subsys.subsys_name
        ELSE subsys.subsys_name
    END,
    subsys.subsys_name,
    CASE
        WHEN subsys.subsys_name LIKE 'legacy_service_%' THEN subsys.url
        ELSE '/api/subsystem_call/' || subsys.subsys_name
    END,
    subsys.is_enable,
    subsys.update_time
FROM subsystem_table AS subsys
WHERE subsys.subsys_name <> 'watchman';

UPDATE access_table AS access
SET service_id = CASE
    WHEN subsys.subsys_name = 'watchman' THEN 1
    ELSE 1000 + subsys.id
END
FROM subsystem_table AS subsys
WHERE subsys.id = access.subsys_id;

UPDATE subsystem_table
SET relate_service_id = 1000 + id
WHERE subsys_name <> 'watchman';

DELETE FROM subsystem_table
WHERE subsys_name = 'watchman'
   OR subsys_name LIKE 'legacy_service_%';

ALTER TABLE access_table
    ALTER COLUMN service_id SET NOT NULL,
    ADD CONSTRAINT access_table_service_id_check CHECK (service_id >= 0),
    DROP COLUMN subsys_id;

ALTER TABLE subsystem_table
    ALTER COLUMN relate_service_id SET NOT NULL,
    ADD CONSTRAINT subsystem_table_relate_service_id_check CHECK (relate_service_id >= 0);

CREATE INDEX access_table_service_id_idx ON access_table (service_id);
CREATE INDEX subsystem_table_relate_service_idx ON subsystem_table (relate_service_id);

SELECT setval(
    pg_get_serial_sequence('service_table', 'id'),
    (SELECT COALESCE(MAX(id), 0) + 1 FROM service_table)
);

COMMIT;
