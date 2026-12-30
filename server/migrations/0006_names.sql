-- Empty until the person gives a name. A last name stays optional.
ALTER TABLE accounts
    ADD COLUMN first_name text NOT NULL DEFAULT '' CHECK (char_length(first_name) <= 50),
    ADD COLUMN last_name text NOT NULL DEFAULT '' CHECK (char_length(last_name) <= 50);
