-- 恢复内置子系统与 admin 管理权限；其他已清理的权限记录不重建。
BEGIN;

INSERT INTO subsystem_table (
    subsys_name,
    url,
    is_enable,
    token,
    update_time
)
VALUES (
    'watchman',
    'http://127.0.0.1:8000',
    true,
    '00000000-0000-0000-0000-000000000000',
    CURRENT_TIMESTAMP
)
ON CONFLICT (subsys_name) DO NOTHING;

INSERT INTO access_table (
    subsys_id,
    group_id,
    group_access,
    is_enable,
    update_time,
    comment
)
SELECT
    subsys.id,
    admin_group.id,
    2,
    true,
    CURRENT_TIMESTAMP,
    'watchman:admin'
FROM subsystem_table AS subsys
JOIN group_table AS admin_group ON admin_group.group_name = 'admin'
WHERE subsys.subsys_name = 'watchman'
  AND subsys.token = '00000000-0000-0000-0000-000000000000'
  AND NOT EXISTS (
      SELECT 1
      FROM access_table AS access
      WHERE access.subsys_id = subsys.id
        AND access.group_id = admin_group.id
  );

COMMIT;
