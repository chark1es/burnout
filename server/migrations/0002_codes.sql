ALTER TABLE accounts DROP COLUMN password_hash;
DROP TABLE resets;

-- NULL delete_for means sign-in, including addresses with no account yet.
CREATE TABLE challenges (
    challenge_hash bytea PRIMARY KEY CHECK (octet_length(challenge_hash) = 32),
    code_hash bytea NOT NULL CHECK (octet_length(code_hash) = 32),
    email text NOT NULL,
    delete_for uuid REFERENCES accounts ON DELETE CASCADE,
    attempts integer NOT NULL DEFAULT 0,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '10 minutes'
);
CREATE INDEX ON challenges(email);
CREATE INDEX ON challenges(expires_at);
GRANT INSERT (challenge_hash, code_hash, email, delete_for) ON challenges TO burnout_app;

CREATE FUNCTION try_code(bytea, uuid) RETURNS TABLE(email text, code_hash bytea)
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    UPDATE public.challenges AS c SET attempts = attempts + 1
    WHERE challenge_hash = $1 AND delete_for IS NOT DISTINCT FROM $2
        AND attempts < 5 AND expires_at > clock_timestamp()
    RETURNING c.email, c.code_hash
$$;

-- Serialize successful claims across devices, including first sign-ins with no account to lock.
CREATE FUNCTION consume_code(bytea, text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended($2, 0));
    DELETE FROM public.challenges WHERE challenge_hash = $1 AND email = $2
        AND expires_at > clock_timestamp();
    IF NOT FOUND THEN RETURN false; END IF;
    DELETE FROM public.challenges WHERE email = $2;
    RETURN true;
END
$$;
REVOKE ALL ON FUNCTION try_code(bytea, uuid), consume_code(bytea, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION try_code(bytea, uuid), consume_code(bytea, text) TO burnout_app;

CREATE OR REPLACE FUNCTION clean_expired() RETURNS void LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog AS $$
    DELETE FROM public.sessions WHERE expires_at <= now() OR deadline <= now();
    DELETE FROM public.challenges WHERE expires_at <= now();
    DELETE FROM public.rate_limits WHERE expires_at <= now();
    DELETE FROM public.estimates WHERE pending_until <= now()
        OR day < (now() AT TIME ZONE 'UTC')::date - 1
$$;
