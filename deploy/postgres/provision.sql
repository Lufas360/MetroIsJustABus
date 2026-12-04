-- Run against the postgres maintenance database, including existing volumes.
-- A session lock serializes concurrent provisioning without resetting any data.
SET statement_timeout = '30s';
SET lock_timeout = '30s';
SELECT pg_advisory_lock(731934141);
DO $$
DECLARE item record;
BEGIN
  FOR item IN SELECT datname, pg_get_userbyid(datdba) AS owner FROM pg_database
              WHERE datname IN ('notifications', 'payment_mock', 'simulator') LOOP
    IF item.owner <> current_user THEN
      RAISE EXCEPTION 'Database % has unexpected owner %', item.datname, item.owner;
    END IF;
  END LOOP;
END $$;
SELECT format('CREATE DATABASE %I OWNER %I', name, current_user)
FROM (VALUES ('notifications'), ('payment_mock'), ('simulator')) AS required(name)
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = name)\gexec
SELECT pg_advisory_unlock(731934141);
