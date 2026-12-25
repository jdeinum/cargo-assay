# cargo-assay

**Find out what's really in a crate before you depend on it.**

cargo-assay is a service that independently checks crates published to crates.io and reports what it finds:

- **Source match:** repackages each crate from the commit it claims to come from, then compares it file by file with what was published.
- **Sandboxed builds:** builds the crate in a microVM and records suspicious behavior, such as a build script opening a network connection.
- **Copycat detection:** looks for crates that are near-duplicates of others, and shows exactly what was changed.

Every result is tied to an exact version and checksum. You get the raw findings plus a default risk score, so you can use the score as is or write your own policy. The goal is for tools like `cargo-deny` to use these results to block risky crates in CI.

# Status

This project is very much in its infancy, and you can expect it will be quite
some time before anything useful comes out of it, I expect at least a month.

I'll write about the progress [here](https://nullspaces.io/blog).

## Development

| Crate                         | Purpose                                                        |
| ----------------------------- | -------------------------------------------------------------- |
| [`db`](crates/db)             | Postgres schema and shared domain types                        |
| [`picker`](crates/picker)     | Records crate versions added or changed in the crates.io index |
| [`verifier`](crates/verifier) | Checks a published crate against its source                    |
| [`worker`](crates/worker)     | Runs checks on recorded versions and stores the results        |

```sh
git config core.hooksPath .githooks   # fmt, clippy, deny on push
just db-up                            # Postgres on :5432 (compose.yaml)
just db-reset                         # wipe its data
just run                              # run picker against it
just work                             # check the versions picker found
just test                             # needs the database too
just check                            # what the pre-push hook runs
just prepare                          # after changing any query!
```
