#!/bin/sh
# Build one distributable binary containing the complete frontend.
set -eu
cd "$(dirname "$0")/.."
npm ci --prefix ui
npm run build --prefix ui
cargo build --release --features embed-ui --locked
