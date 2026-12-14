#!/bin/sh
# Apply setup.yaml to a fresh Palomar with Paloma and check that it converges:
# drift before, a clean apply, no drift after, and a second apply that changes nothing.
#
#   PALOMA_BIN    Paloma executable (default: paloma on PATH)
#   PALOMAR_URL   Palomar origin (default: http://127.0.0.1:4590)
#   PALOMAR_BIN   optional Palomar executable; when set, the script starts it on the
#                 port in PALOMAR_URL and stops it on exit
set -eu
here=$(cd "$(dirname "$0")" && pwd)
manifest=$here/setup.yaml
paloma=${PALOMA_BIN:-paloma}
url=${PALOMAR_URL:-http://127.0.0.1:4590}

work=$(mktemp -d)
server=
cleanup() {
    [ -z "$server" ] || kill "$server" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

if [ -n "${PALOMAR_BIN:-}" ]; then
    "$PALOMAR_BIN" --host 127.0.0.1 --port "${url##*:}" >"$work/palomar.log" 2>&1 &
    server=$!
fi
attempt=0
until curl -fsS -o /dev/null "$url/_palomar/health" 2>/dev/null; do
    attempt=$((attempt + 1))
    if [ "$attempt" -ge 100 ]; then
        echo "Palomar is not answering at $url" >&2
        [ ! -f "$work/palomar.log" ] || cat "$work/palomar.log" >&2
        exit 1
    fi
    sleep 0.1
done

# Paloma reads its target from the environment. The config file is a throwaway, so a
# profile on this machine can never send the manifest to a real account.
export PALOMA_CONFIG="$work/paloma.toml"
export PALOMA_GRAPH_URL="$url"
export PALOMA_TOKEN="${PALOMAR_TOKEN:-EMULATOR_TOKEN}"
export PALOMA_PHONE_NUMBER_ID=1000000000000201
export PALOMA_WABA_ID=1000000000000101
export PALOMA_API_VERSION=v26.0
export NO_COLOR=1

# Run one Paloma command, show its output, and fail unless it exits with $1.
expect() {
    want=$1
    shift
    echo "\$ paloma $*"
    got=0
    "$paloma" "$@" >"$work/out" 2>&1 || got=$?
    cat "$work/out"
    if [ "$got" -ne "$want" ]; then
        echo "expected exit $want, got $got" >&2
        exit 1
    fi
}

expect 1 diff -f "$manifest"
expect 0 apply -f "$manifest" --yes
expect 0 diff -f "$manifest"
expect 0 apply -f "$manifest" --yes
if grep -qv ' unchanged$' "$work/out"; then
    echo "the second apply changed something; the manifest is not idempotent" >&2
    exit 1
fi
echo "ok: setup.yaml converges"
