#!/bin/sh
# Keep Intel execution coverage on Apple Silicon without an Intel hosted runner.
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo 'Rosetta validation requires a native Apple Silicon macOS shell.' >&2
    exit 1
fi
if ! arch -x86_64 /usr/bin/true; then
    echo 'Rosetta is required; install it before running this validation.' >&2
    exit 1
fi

# The compiler stays native; Cargo explicitly runs Intel test executables via Rosetta.
export CARGO_BUILD_TARGET=x86_64-apple-darwin
export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER='arch -x86_64'
export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-0}
export CARGO_PROFILE_TEST_DEBUG=${CARGO_PROFILE_TEST_DEBUG:-0}
sh scripts/preflight.sh
cargo build --release --locked
binary="${CARGO_TARGET_DIR:-target}/x86_64-apple-darwin/release/palomar"
lipo "$binary" -verify_arch x86_64
arch -x86_64 "$binary" --version
cargo test --locked --test http_transport --test media_links -- --ignored
