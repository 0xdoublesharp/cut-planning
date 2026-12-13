#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to a disposable build directory}"
: "${TMPDIR:?Set TMPDIR to a disposable directory}"
root=$(mktemp -d "$TMPDIR/workshop-fuzz.XXXXXX")
mkdir "$root/corpus"
cargo +nightly fuzz run --target-dir "$CARGO_TARGET_DIR/fuzz" workshop "$root/corpus" -- \
    -artifact_prefix="$root/" -max_len=112 -seed=20261213 -runs="${RUNS:-10000}" -timeout=25
