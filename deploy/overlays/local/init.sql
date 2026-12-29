-- Local demonstration database only. Production logins are provisioned separately.
CREATE ROLE burnout_app LOGIN PASSWORD 'local-app' NOSUPERUSER NOCREATEROLE NOBYPASSRLS;
