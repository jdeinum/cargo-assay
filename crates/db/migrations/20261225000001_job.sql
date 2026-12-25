CREATE TYPE job_kind   AS ENUM ('verify');
CREATE TYPE job_status AS ENUM ('queued', 'running', 'done', 'failed');

-- One check of one version. Also the worker's queue.
CREATE TABLE job (
    id               BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    version_id       BIGINT NOT NULL REFERENCES version (id) ON DELETE CASCADE,
    kind             job_kind NOT NULL,
    -- What did the check. A change to any of these means a new job.
    validator        TEXT NOT NULL,
    toolchain        TEXT NOT NULL,
    env_rev          INT NOT NULL,
    -- 'failed' means we couldn't do the check. A crate that doesn't pass the
    -- check is 'done', see the result.
    status           job_status NOT NULL DEFAULT 'queued',
    attempts         INT NOT NULL DEFAULT 0,
    -- Not claimed before this, to wait between attempts.
    run_after        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A job still running after this has lost its worker.
    lease_expires_at TIMESTAMPTZ,
    last_error       TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at      TIMESTAMPTZ,
    UNIQUE (version_id, kind, validator, toolchain, env_rev),
    CHECK ((status = 'running') = (lease_expires_at IS NOT NULL))
);

CREATE INDEX job_queued ON job (run_after, id) WHERE status = 'queued';
CREATE INDEX job_running ON job (lease_expires_at) WHERE status = 'running';

-- The verifier's report.
CREATE TABLE verify_result (
    job_id        BIGINT PRIMARY KEY REFERENCES job (id) ON DELETE CASCADE,
    outcome       TEXT NOT NULL CHECK (outcome IN (
        'match', 'mismatch', 'no_repository', 'repository_unavailable',
        'no_vcs_info', 'commit_missing', 'package_failed'
    )),
    -- Where the crate says it was published from, if it does.
    repository    TEXT,
    source_commit TEXT,
    path_in_vcs   TEXT
);

CREATE INDEX verify_result_outcome ON verify_result (outcome);

-- The files that differ.
CREATE TABLE verify_file (
    job_id           BIGINT NOT NULL REFERENCES verify_result (job_id) ON DELETE CASCADE,
    path             TEXT NOT NULL,
    -- Null if the file is only in the source.
    published_sha256 TEXT,
    -- Null if the file is only in the published crate.
    source_sha256    TEXT,
    -- For Cargo.toml, the values that differ: [{key, published, source}].
    changed_values   JSONB NOT NULL,
    PRIMARY KEY (job_id, path)
);
