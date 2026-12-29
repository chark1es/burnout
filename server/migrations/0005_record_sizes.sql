-- Count uncompressed JSON, including escapes, without expanding the diary on every push.
ALTER TABLE records ADD COLUMN data_bytes integer
    GENERATED ALWAYS AS (octet_length(data::text)) STORED;
