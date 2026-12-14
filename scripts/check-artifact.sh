#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CUT_PLANNING_DIST:?Build the packages first}"
: "${TMPDIR:?Use a disposable directory}"
exec node bindings/test/packages.mjs "$@"
