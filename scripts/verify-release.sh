#!/bin/sh
# Complete release validation. Requires a normal developer shell with Docker access.
set -eu
cd "$(dirname "$0")/.."
missing=0
for tool in cargo npm node docker; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "Missing required tool: $tool" >&2
        missing=1
    fi
done
if ! command -v cargo-deny >/dev/null 2>&1; then
    echo 'Missing cargo-deny. Install with: cargo install cargo-deny --locked' >&2
    missing=1
fi
if [ "$missing" != 0 ]; then exit 1; fi
# Fail before expensive builds if the daemon is unavailable or inaccessible.
docker info >/dev/null
npm ci --prefix ui
PALOMAR_CHECK_UI=1 PALOMAR_CHECK_DEPS=1 sh scripts/preflight.sh
# This explicit command installs the browser version pinned by Playwright.
npm exec --prefix ui -- playwright install chromium
npm run test:browser --prefix ui
cargo test --locked --test http_transport -- --ignored
sh scripts/verify-pywa.sh
if [ -n "${PALOMAR_PALOMA_BIN:-}" ]; then
    cargo build --locked
    node scripts/update-client-fixtures.mjs --check
    node compat/paloma/live.mjs
else
    echo 'Paloma client integration not requested; set PALOMAR_PALOMA_BIN to opt in.'
fi
cargo build --release --features embed-ui --locked
docker build --tag palomar:validation .
sh scripts/container-smoke.sh palomar:validation
echo 'Release validation passed. Review ui/playwright-report/ and the UI screenshots before committing.'
