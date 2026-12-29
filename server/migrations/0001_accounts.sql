-- Run as a dedicated schema owner. Provision burnout_app separately.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO burnout_app;
GRANT SELECT ON _sqlx_migrations TO burnout_app;

CREATE TABLE accounts (
    user_id uuid PRIMARY KEY,
    email text UNIQUE NOT NULL,
    password_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0)
);
CREATE TABLE sessions (
    user_id uuid REFERENCES accounts ON DELETE CASCADE,
    digest bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '30 days',
    deadline timestamptz NOT NULL DEFAULT now() + interval '180 days',
    PRIMARY KEY (user_id, digest)
);
CREATE INDEX ON sessions(expires_at);
CREATE TABLE resets (
    user_id uuid PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
    digest bytea NOT NULL,
    expires_at timestamptz NOT NULL
);
CREATE TABLE records (
    user_id uuid REFERENCES accounts ON DELETE CASCADE,
    kind text NOT NULL,
    id text NOT NULL,
    rev bigint NOT NULL CHECK (rev > 0),
    data jsonb, -- SQL NULL is a tombstone.
    PRIMARY KEY (user_id, kind, id),
    UNIQUE (user_id, rev)
);
CREATE TABLE entitlements (
    user_id uuid REFERENCES accounts ON DELETE CASCADE,
    feature text NOT NULL,
    source text NOT NULL,
    expires_at timestamptz,
    PRIMARY KEY (user_id, feature, source)
);
CREATE TABLE entitlement_events (
    user_id uuid REFERENCES accounts ON DELETE CASCADE,
    source text NOT NULL,
    external_ref text NOT NULL,
    PRIMARY KEY (user_id, source, external_ref),
    UNIQUE (source, external_ref)
);
CREATE TABLE estimates (
    user_id uuid REFERENCES accounts ON DELETE CASCADE,
    request_id uuid NOT NULL,
    day date NOT NULL DEFAULT (now() AT TIME ZONE 'UTC')::date,
    pending_until timestamptz DEFAULT now() + interval '3 minutes',
    PRIMARY KEY (user_id, request_id)
);
CREATE INDEX ON estimates (user_id, day);
CREATE INDEX ON estimates (day);
CREATE TABLE rate_limits (
    bucket bytea PRIMARY KEY,
    hits integer NOT NULL,
    expires_at timestamptz NOT NULL
);
CREATE INDEX ON rate_limits(expires_at);

DO $$
DECLARE tab text;
BEGIN
    FOREACH tab IN ARRAY ARRAY['accounts','sessions','resets','records','entitlements','entitlement_events','estimates'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', tab);
        EXECUTE format($policy$CREATE POLICY own ON %I TO burnout_app
            USING (user_id = NULLIF(current_setting('burnout.user_id', true), '')::uuid)
            WITH CHECK (user_id = NULLIF(current_setting('burnout.user_id', true), '')::uuid)$policy$, tab);
    END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE, DELETE ON accounts, sessions, resets, estimates, rate_limits TO burnout_app;
GRANT SELECT, INSERT, UPDATE ON records TO burnout_app;
GRANT SELECT ON entitlements TO burnout_app;

-- Narrow pre-authentication lookups and maintenance only. No dynamic SQL.
CREATE FUNCTION account_for_email(text) RETURNS uuid LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog AS $$
    SELECT user_id FROM public.accounts WHERE email = $1
$$;
CREATE FUNCTION account_for_session(bytea) RETURNS uuid LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog AS $$
    UPDATE public.sessions SET expires_at = LEAST(deadline, now() + interval '30 days')
    WHERE digest = $1 AND expires_at > now() AND deadline > now()
    RETURNING user_id
$$;
CREATE FUNCTION clean_expired() RETURNS void LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog AS $$
    DELETE FROM public.sessions WHERE expires_at <= now() OR deadline <= now();
    DELETE FROM public.resets WHERE expires_at <= now();
    DELETE FROM public.rate_limits WHERE expires_at <= now();
    DELETE FROM public.estimates WHERE pending_until <= now()
        OR day < (now() AT TIME ZONE 'UTC')::date - 1
$$;
REVOKE ALL ON FUNCTION account_for_email(text), account_for_session(bytea), clean_expired() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION account_for_email(text), account_for_session(bytea), clean_expired() TO burnout_app;
