# picker

Records every crate version added or changed in the crates.io index.

## How it works

1. Opens a bare clone of the index at `index.path`, cloning it if missing.
2. Checks that `refs/heads/crates-index-diff_last-seen` matches the commit of
   the last stored cycle. The database wins. On a mismatch it logs a warning
   and moves the ref to the stored commit, or deletes the ref if nothing is
   stored. It only fails if the stored commit isn't in the clone.
3. Fetches and diffs from that ref. With no ref yet, that means the whole index.
4. Keeps every added, yanked or unyanked version published after the cutoff
   (`index.published_after`). Deletions are ignored for now.
5. If none are left, it logs that and stops. Nothing is stored and the ref
   stays put.
6. Otherwise, it stores the cycle and its versions in one transaction, then
   advances the ref.

Inserts are `ON CONFLICT DO NOTHING`, so a failed run is just rerun. The ref
also pins the objects we diff from, so index squashes don't lose our place.

It does one pass and exits. Scheduling (systemd timer or an internal loop) is
still open.

## Configuration

`just run` uses the [`picker.toml`](picker.toml) in this directory. On its own, the binary
looks in the current directory.

Read from `picker.toml` (or `--config <path>` / `PICKER_CONFIG`). The file is
optional, every setting has a default. Any setting can be overridden with
`PICKER__<SECTION>__<KEY>`, e.g. `PICKER__INDEX__LOOKBACK_DAYS=30`.

| Setting                 | Default           |                                                            |
| ----------------------- | ----------------- | ---------------------------------------------------------- |
| `database.url`          | required          | Postgres URL. Secret: set via `PICKER__DATABASE__URL` only |
| `index.path`            | `crates.io-index` | Bare clone of the index, cloned if missing                 |
| `index.published_after` | unset             | RFC 3339 cutoff. Earlier versions are ignored              |
| `index.lookback_days`   | `180`             | Cutoff when `published_after` is unset                     |

Unknown keys are an error. Logging follows `RUST_LOG` (default `info`).

## Schema

Migrations live in [`db`](../db) and are applied at startup. The picker writes:

- `crate(id, name UNIQUE)`
- `version(id, crate_id → crate, version, checksum, published_at, UNIQUE(crate_id, version))`
- `cycle(id, index_commit, published_after, recorded_at)`: one row per run
- `cycle_version(cycle_id → cycle, version_id → version)`: what each run found
