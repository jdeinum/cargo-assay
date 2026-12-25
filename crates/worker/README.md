# worker

Checks the versions [`picker`](../picker) recorded and stores the results. For
now that means running the [`verifier`](../verifier) on each one.

## How it works

1. Every minute, creates a job for each version that doesn't have one yet for
   the current validator, cargo version and `ENV_REV`. Changing any of those
   rechecks every version.
2. Takes a semaphore permit, then claims the next job. At most
   `worker.max_jobs` run at once.
3. Downloads the `.crate` file and compares it with the checksum in the index.
4. Hands it to a runner, which returns a report. The only runner so far starts
   the verifier as a local process. A Firecracker one will come later.
5. Stores the report and marks the job done, in one transaction.

If a step fails, the job is queued again after a delay, up to
`worker.max_attempts` times. A crate that doesn't match its source is not a
failure: that job is done, and the report says what differs.

A claimed job has a lease. If the worker dies, the lease runs out and the job is
queued again. Several workers can share a database.

On Ctrl+C or SIGTERM, it stops claiming and waits for the running jobs. A second
signal quits right away.

## Configuration

`just work` uses the [`worker.toml`](worker.toml) in this directory. On its own, the binary
looks in the current directory.

Read from `worker.toml` (or `--config <path>` / `WORKER_CONFIG`). The file is
optional, every setting has a default. Any setting can be overridden with
`WORKER__<SECTION>__<KEY>`, e.g. `WORKER__WORKER__MAX_JOBS=8`.

| Setting                   | Default                 |                                                            |
| ------------------------- | ----------------------- | ---------------------------------------------------------- |
| `database.url`            | required                | Postgres URL. Secret: set via `WORKER__DATABASE__URL` only |
| `worker.max_jobs`         | `4`                     | Jobs to run at once                                        |
| `worker.max_attempts`     | `3`                     | Tries before a job is marked failed                        |
| `worker.job_timeout_secs` | `600`                   | Limit for one attempt, including the download              |
| `worker.verifier`         | next to the worker      | The verifier binary                                        |

`--validator` and `--runner` pick the implementations to use.
