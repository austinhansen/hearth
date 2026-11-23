#!/bin/sh
# Run Hearth for development at http://127.0.0.1:7575. Saving a file in src/, templates/,
# static/ or migrations/ rebuilds and restarts it, and open pages reload themselves.
#
#   dev/run.sh            # rebuild on save (needs watchexec: brew install watchexec)
#   dev/run.sh --once     # build and run once
#   dev/run.sh --release  # other arguments go to cargo
set -e
cd "$(dirname "$0")/.."

watch=1
if [ "$1" = "--once" ]; then watch=; shift; fi

export HEARTH_BIND="${HEARTH_BIND:-127.0.0.1:7575}"
# Separate from ./data so a development board never mixes with a real one.
export HEARTH_DATA_DIR="${HEARTH_DATA_DIR:-data/dev}"

if [ -n "$watch" ] && ! command -v watchexec >/dev/null 2>&1; then
  echo "dev/run.sh: install watchexec (brew install watchexec) to rebuild on save; running once." >&2
  watch=
fi
if [ -z "$watch" ]; then
  exec cargo run "$@"
fi

export HEARTH_DEV_RELOAD=1
exec watchexec --restart --stop-timeout 5s \
  --watch src --watch templates --watch static --watch migrations --watch Cargo.toml \
  -- cargo run "$@"
