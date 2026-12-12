#!/usr/bin/env bash
# Use the canonical installer; the desktop has one supported model.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
if (( $# )); then
    echo 'Usage: bash update.sh (no alternate model or backend options)' >&2
    exit 1
fi
exec bash install.sh --no-launch
