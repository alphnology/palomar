#!/bin/sh
# Regenerate the checked-in Rust-to-TypeScript event contract after a wire change.
set -eu
cd "$(dirname "$0")/.."
PALOMAR_UPDATE_PROTOCOL_FIXTURES=1 cargo test --locked --lib events::protocol_fixture
