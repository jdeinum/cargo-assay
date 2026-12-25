-- Fixed when a version is published, and copied from its index entry.
ALTER TABLE version
    -- Hex SHA-256 of the .crate file. Results are tied to this.
    ADD COLUMN checksum     TEXT NOT NULL,
    ADD COLUMN published_at TIMESTAMPTZ NOT NULL;
