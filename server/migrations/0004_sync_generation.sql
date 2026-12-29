CREATE TABLE sync_generation (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    generation uuid NOT NULL DEFAULT gen_random_uuid()
);
INSERT INTO sync_generation DEFAULT VALUES;
GRANT SELECT ON sync_generation TO burnout_app;
