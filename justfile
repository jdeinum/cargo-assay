# Local dev database
db_url := "postgres://picker:picker@localhost:5432/picker"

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
    DATABASE_URL={{db_url}} cargo sqlx migrate run --source crates/picker/migrations
    DATABASE_URL={{db_url}} cargo sqlx prepare --workspace

run *args:
    PICKER__DATABASE__URL={{db_url}} cargo run -p picker -- {{args}}
