-- A missing row means the common limit from ESTIMATES_DAILY_LIMIT.
CREATE TABLE estimate_limits (
    user_id uuid PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
    daily integer NOT NULL CHECK (daily BETWEEN 1 AND 10000)
);
ALTER TABLE estimate_limits ENABLE ROW LEVEL SECURITY;
CREATE POLICY own ON estimate_limits TO burnout_app
    USING (user_id = NULLIF(current_setting('burnout.user_id', true), '')::uuid);
GRANT SELECT ON estimate_limits TO burnout_app;

-- The runtime login still cannot write grants or limits directly. These narrow
-- functions serve the admin API, which checks ADMIN_API_TOKEN first. They only
-- touch the 'admin' source, so access from a payment provider stays intact.
CREATE FUNCTION admin_accounts(account uuid, search text, most integer) RETURNS TABLE(
    id uuid, email text, first_name text, last_name text,
    granted boolean, grant_until timestamptz, other_access boolean,
    daily integer, used bigint
) LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT a.user_id, a.email, a.first_name, a.last_name,
        g.user_id IS NOT NULL, g.expires_at,
        EXISTS (SELECT FROM public.entitlements o WHERE o.user_id = a.user_id
            AND o.feature = 'estimates' AND o.source <> 'admin'
            AND (o.expires_at IS NULL OR o.expires_at > now())),
        l.daily,
        (SELECT count(*) FROM public.estimates e WHERE e.user_id = a.user_id
            AND e.day = (now() AT TIME ZONE 'UTC')::date
            AND (e.pending_until IS NULL OR e.pending_until > now()))
    FROM public.accounts a
    LEFT JOIN public.entitlements g ON g.user_id = a.user_id
        AND g.feature = 'estimates' AND g.source = 'admin'
        AND (g.expires_at IS NULL OR g.expires_at > now())
    LEFT JOIN public.estimate_limits l ON l.user_id = a.user_id
    WHERE (account IS NULL OR a.user_id = account)
        AND (search = '' OR a.user_id::text = lower(search)
            OR strpos(lower(a.email || ' ' || a.first_name || ' ' || a.last_name), lower(search)) > 0)
    ORDER BY starts_with(a.email, lower(search)) DESC, a.created_at DESC, a.user_id
    LIMIT most
$$;

-- NULL is lifetime access. Replaces the current admin grant.
CREATE FUNCTION admin_grant(account uuid, until timestamptz) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    INSERT INTO public.entitlements(user_id, feature, source, expires_at)
    SELECT user_id, 'estimates', 'admin', until FROM public.accounts WHERE user_id = account
    ON CONFLICT (user_id, feature, source) DO UPDATE SET expires_at = excluded.expires_at
$$;
CREATE FUNCTION admin_clear(account uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    DELETE FROM public.entitlements
    WHERE user_id = account AND feature = 'estimates' AND source = 'admin'
$$;

-- Only active timed grants. A NULL account extends all of them.
CREATE FUNCTION admin_extend(account uuid, days integer) RETURNS bigint
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    WITH extended AS (
        UPDATE public.entitlements SET expires_at = expires_at + make_interval(days => $2)
        WHERE feature = 'estimates' AND source = 'admin' AND expires_at > now()
            AND (account IS NULL OR user_id = account)
        RETURNING 1
    ) SELECT count(*) FROM extended
$$;

-- NULL returns the account to the common limit.
CREATE FUNCTION admin_limit(account uuid, daily integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    IF $2 IS NULL THEN
        DELETE FROM public.estimate_limits l WHERE l.user_id = $1;
    ELSE
        INSERT INTO public.estimate_limits AS l
        SELECT a.user_id, $2 FROM public.accounts a WHERE a.user_id = $1
        ON CONFLICT (user_id) DO UPDATE SET daily = excluded.daily;
    END IF;
END
$$;
REVOKE ALL ON FUNCTION admin_accounts(uuid, text, integer), admin_grant(uuid, timestamptz),
    admin_clear(uuid), admin_extend(uuid, integer), admin_limit(uuid, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_accounts(uuid, text, integer), admin_grant(uuid, timestamptz),
    admin_clear(uuid), admin_extend(uuid, integer), admin_limit(uuid, integer) TO burnout_app;
