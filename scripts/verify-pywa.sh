#!/bin/sh
# Opt-in SDK gate: no Python package dependency in ordinary cargo tests.
# Requires the pinned Node version for the independent encrypted Flow endpoint.
# Runs the pinned Pywa SDK over real loopback HTTP against a fresh Palomar process.
set -eu
cd "$(dirname "$0")/.."
mkdir -p local
fail() {
    python3 compat/pywa/run.py --setup-failed "$1"
    exit 1
}
cargo build --locked || fail build
python3 -m unittest discover -s compat/pywa -p 'test_*.py' || fail harness
python3 -m venv local/pywa-venv || fail dependencies
local/pywa-venv/bin/python -m pip install --disable-pip-version-check \
    --cache-dir local/pip-cache --timeout 10 --retries 1 \
    -r compat/pywa/requirements.txt || fail dependencies
local/pywa-venv/bin/python compat/pywa/run.py
