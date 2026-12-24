-- One run of picker: the index commit it diffed up to.
CREATE TABLE cycle (
    id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    index_commit TEXT NOT NULL,
    since        TIMESTAMPTZ NOT NULL,
    recorded_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The versions each cycle found changed.
CREATE TABLE cycle_version (
    cycle_id   BIGINT NOT NULL REFERENCES cycle (id) ON DELETE CASCADE,
    version_id BIGINT NOT NULL REFERENCES version (id) ON DELETE CASCADE,
    PRIMARY KEY (cycle_id, version_id)
);

CREATE INDEX cycle_version_version_id ON cycle_version (version_id);
