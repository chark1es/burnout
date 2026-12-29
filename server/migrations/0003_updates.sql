-- Keep the names of retired bundles reserved even after removing their bytes.
CREATE TABLE bundles (
    name text PRIMARY KEY,
    uploaded bigint GENERATED ALWAYS AS IDENTITY,
    data bytea
);
CREATE TABLE ui_manifest (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    bundle text NOT NULL REFERENCES bundles(name),
    data bytea NOT NULL
);
GRANT SELECT, INSERT, UPDATE (data) ON bundles TO burnout_app;
GRANT SELECT, INSERT, UPDATE ON ui_manifest TO burnout_app;
