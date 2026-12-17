BEGIN;

ALTER TABLE access_table
    ADD COLUMN subsys_id INTEGER;

INSERT INTO subsystem_table (
    subsys_name,
    url,
    is_enable,
    relate_service_id,
    token,
    update_time
)
VALUES (
    'watchman',
    'http://127.0.0.1:8000',
    true,
    0,
    '00000000-0000-0000-0000-000000000000',
    CURRENT_TIMESTAMP
)
ON CONFLICT (subsys_name) DO NOTHING;

UPDATE access_table AS access
SET subsys_id = subsys.id
FROM subsystem_table AS subsys
WHERE subsys.relate_service_id = access.service_id;

UPDATE access_table AS access
SET subsys_id = subsys.id
FROM subsystem_table AS subsys, service_table AS service
WHERE access.subsys_id IS NULL
  AND service.id = access.service_id
  AND service.service_name = subsys.subsys_name;

UPDATE access_table AS access
SET subsys_id = subsys.id
FROM subsystem_table AS subsys, service_table AS service
WHERE access.subsys_id IS NULL
  AND service.id = access.service_id
  AND service.service_point = '/api/subsystem_call/' || subsys.subsys_name;

UPDATE access_table AS access
SET subsys_id = watchman.id
FROM subsystem_table AS watchman, service_table AS service
WHERE access.subsys_id IS NULL
  AND watchman.subsys_name = 'watchman'
  AND service.id = access.service_id
  AND (
      service.service_name IN ('user', 'group', 'service', 'access', 'subsys', 'webhook', 'reload')
      OR service.service_point IN (
          '/api/user',
          '/api/group',
          '/api/service',
          '/api/access',
          '/api/subsystem',
          '/api/webhook',
          '/api/reload'
      )
      OR service.service_point LIKE '/api/auth/%'
  );

INSERT INTO subsystem_table (
    subsys_name,
    url,
    is_enable,
    relate_service_id,
    token,
    update_time
)
SELECT
    'legacy_service_' || service.id,
    service.service_point,
    false,
    service.id,
    md5('legacy-service-' || service.id)::uuid,
    service.update_time
FROM service_table AS service
WHERE EXISTS (
    SELECT 1
    FROM access_table AS access
    WHERE access.service_id = service.id
      AND access.subsys_id IS NULL
);

UPDATE access_table AS access
SET subsys_id = subsys.id
FROM subsystem_table AS subsys
WHERE access.subsys_id IS NULL
  AND subsys.relate_service_id = access.service_id;

ALTER TABLE access_table
    ALTER COLUMN subsys_id SET NOT NULL,
    ADD CONSTRAINT access_table_subsys_id_check CHECK (subsys_id >= 0),
    DROP COLUMN service_id;

ALTER TABLE subsystem_table
    DROP COLUMN relate_service_id;

DROP TABLE service_table;

CREATE INDEX access_table_subsys_id_idx ON access_table (subsys_id);

COMMIT;
