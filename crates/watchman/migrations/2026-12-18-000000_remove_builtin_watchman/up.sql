BEGIN;

DELETE FROM access_table AS access
USING subsystem_table AS subsys
WHERE access.subsys_id = subsys.id
  AND subsys.subsys_name = 'watchman'
  AND subsys.token = '00000000-0000-0000-0000-000000000000';

DELETE FROM subsystem_table
WHERE subsys_name = 'watchman'
  AND token = '00000000-0000-0000-0000-000000000000';

COMMIT;
