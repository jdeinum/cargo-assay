# Local dev database
db_url := "postgres://picker:picker@localhost:5432/picker"
# Same server, for tests to create their databases from
db_admin_url := "postgres://picker:picker@localhost:5432/postgres"

# Start the dev database and wait until it's ready
db-up:
    docker compose up -d --wait

# Stop the dev database. Data is kept.
db-down:
    docker compose down

# Stop the dev database and delete its data
db-reset:
    docker compose down --volumes

# fmt, clippy and deny
check:
    .githooks/pre-push

# Regenerate .sqlx offline query data. Run after changing a query!
prepare:
    DATABASE_URL={{db_url}} cargo sqlx migrate run --source crates/db/migrations
    DATABASE_URL={{db_url}} cargo sqlx prepare --workspace

# Run the queue tests. Each gets its own temporary database.
test:
    DATABASE_URL={{db_admin_url}} cargo test --workspace

run *args:
    PICKER_CONFIG=crates/picker/picker.toml PICKER__DATABASE__URL={{db_url}} cargo run -p picker -- {{args}}

# The worker runs the verifier binary next to it, so build both
work *args:
    cargo build -p worker -p verifier
    WORKER_CONFIG=crates/worker/worker.toml WORKER__DATABASE__URL={{db_url}} cargo run -p worker -- {{args}}
