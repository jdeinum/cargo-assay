-- A crate, identified by its name in the crates.io index.
CREATE TABLE crate (
    id   BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);

-- A published version of a crate.
CREATE TABLE version (
    id       BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    crate_id BIGINT NOT NULL REFERENCES crate (id) ON DELETE CASCADE,
    version  TEXT NOT NULL,
    UNIQUE (crate_id, version)
);
