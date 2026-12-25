#!/bin/sh
# Run Hearth for development at http://127.0.0.1:7575. Saving a file in src/, templates/,
# static/ or migrations/ rebuilds and restarts it, and open pages reload themselves.
#
#   dev/run.sh            # everything in Docker; the only requirement is Docker
#   dev/run.sh --local    # use the Rust toolchain on this machine instead (faster builds)
#   dev/run.sh --forge    # compile with Forge instead of regular Rust (see the README)
#   dev/run.sh --once     # build and run once, without watching
#   dev/run.sh --release  # any other arguments go to cargo
#
# Inside the dev container (or the app container) it runs Hearth directly.
set -e
cd "$(dirname "$0")/.."

local_rust= watch=1 forge=
while :; do
  case "$1" in
    --local) local_rust=1; shift ;;
    --forge) forge=1; shift ;;
    --once) watch=; shift ;;
    *) break ;;
  esac
done

if [ -z "$HEARTH_DEV_CONTAINER" ]; then
  if [ -z "$local_rust" ]; then
    # Build Hearth in the dev image and run this script again inside it.
    # The first run downloads the image and compiles dependencies, which takes a few minutes.
    once_flag=
    [ -z "$watch" ] && once_flag=--once
    forge_flag=
    [ -n "$forge" ] && forge_flag=--forge
    tty_flag=
    [ -t 0 ] || tty_flag=-T  # no terminal (e.g. run from a script): don't ask Docker for one
    exec docker compose -f dev/docker-compose.yml run --rm --build --service-ports $tty_flag \
      app dev/run.sh $once_flag $forge_flag "$@"
  fi

  # --local: settings for a build on this machine.
  export HEARTH_BIND="${HEARTH_BIND:-127.0.0.1:7575}"
  # Separate from ./data so a development board never mixes with a real one.
  export HEARTH_DATA_DIR="${HEARTH_DATA_DIR:-data/dev}"
fi

# The command that builds and runs Hearth, without its arguments.
cargo=cargo
if [ -n "$forge" ]; then
  # The dev image installs Forge as rforge, since Foundry has a `forge` too.
  if ! command -v rforge >/dev/null 2>&1; then
    echo "dev/run.sh: Forge isn't installed here. It comes with the dev container: run" >&2
    echo "            dev/run.sh --forge without --local, or rebuild the container if you're in it." >&2
    exit 1
  fi
  cargo=rforge
fi

if [ -n "$watch" ] && ! command -v watchexec >/dev/null 2>&1; then
  echo "dev/run.sh: tip: install watchexec (brew install watchexec) to rebuild and reload on save," >&2
  echo "            or run dev/run.sh without --local to do everything in Docker." >&2
  watch=
fi
if [ -z "$watch" ]; then
  exec $cargo run "$@"
fi

# Serves static/ straight from disk and adds the live-reload script to every page: front-end
# edits show up without a rebuild (stylesheets without even a reload).
export HEARTH_DEV_RELOAD=1
# Rust, templates (compiled in) and migrations need a rebuild. --restart: stop the running
# server before starting the new build (it holds the port).
exec watchexec --restart --stop-timeout 5s \
  --watch src --watch templates --watch migrations --watch build.rs --watch Cargo.toml \
  -- $cargo run "$@"
