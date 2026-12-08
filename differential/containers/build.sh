#!/bin/sh
# Builds the image of a tool and runs its smoke test.
# Run it as `build.sh TOOL TAG` with more arguments for `podman build` after them.
# The logs go to `$DIFFERENTIAL_OUT/containers`, outside the repository.
set -u
tool=$1
tag=$2
shift 2
logs=${DIFFERENTIAL_OUT:?set DIFFERENTIAL_OUT to the folder for the logs, outside the repository}/containers
mkdir -p "$logs"
cd "$(dirname "$0")/$tool"
start=$(date +%s)
podman build -t "localhost/tersely-docdiff-$tool:$tag" "$@" -f Containerfile . > "$logs/$tool-build.log" 2>&1
status=$?
echo "build_seconds=$(($(date +%s) - start)) rc=$status" >> "$logs/$tool-build.log"
if [ "$status" = 0 ]; then
  podman run --rm "localhost/tersely-docdiff-$tool:$tag" sh /usr/local/bin/smoke.sh > "$logs/$tool-smoke.log" 2>&1
  echo "smoke_rc=$?" >> "$logs/$tool-smoke.log"
fi
