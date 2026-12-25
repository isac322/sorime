#!/usr/bin/env bash
# Tests sorime-proxy in a container with a real KWin. Nothing touches the desktop of the host.
#
#   tests/e2e/run.sh [part of a test name]...
#
# CONTAINER_ENGINE   docker or podman. Default: the one that is installed.
# SORIME_E2E_CACHE   Volume or directory for the build. Default: the volume sorime-e2e.
#                    A directory has to be writable for the user e2e of the container.
#
# The packages are as old as the image. To renew them:
#   docker build --no-cache --tag sorime-e2e --file tests/e2e/Containerfile tests/e2e
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
engine=${CONTAINER_ENGINE:-$(basename "$(command -v docker || command -v podman)")} || {
    echo "docker or podman is required" >&2
    exit 1
}

"$engine" build --tag sorime-e2e --file "$here/Containerfile" "$here"
# Cargo compares only times, so each checkout needs a target directory of its own.
target=/cache/target-$(cksum <<<"$repo" | cut -d' ' -f1)
exec "$engine" run --rm --init --security-opt label=disable --env "CARGO_TARGET_DIR=$target" \
    --volume "$repo:/src:ro" --volume "${SORIME_E2E_CACHE:-sorime-e2e}:/cache" \
    sorime-e2e sh -c 'cargo build --release --locked -p sorime-proxy && exec python tests/e2e/tests.py "$@"' sh "$@"
