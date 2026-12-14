#!/bin/sh
# Keep local validation and CI on the same path; stop at the first failed check.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
sh -n examples/paloma-iac/run.sh
if [ "${PALOMAR_CHECK_UI:-0}" = "1" ]; then
    npm run format:check --prefix ui
    npm run build --prefix ui
    npm test --prefix ui
    node --check compat/paloma/live.mjs
    node --check compat/paloma/server.mjs
    node --check scripts/update-client-fixtures.mjs
    node --test compat/paloma/safety.test.mjs compat/paloma/report.test.mjs
    cargo clippy --workspace --all-targets --features embed-ui --locked -- -D warnings
    cargo test --workspace --features embed-ui --locked
fi
if [ "${PALOMAR_CHECK_DEPS:-0}" = "1" ]; then
    cargo deny check
fi
