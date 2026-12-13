#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${TMPDIR:?Set TMPDIR to a disposable build directory}"
jar="${TLA2TOOLS:-$HOME/.local/share/tla2tools/tla2tools.jar}"
[[ -f "$jar" ]] || { echo "Set TLA2TOOLS to tla2tools.jar" >&2; exit 1; }
dest=$(mktemp -d "$TMPDIR/workshop.XXXXXXXX")
cp proofs/Workshop.{tla,cfg} "$dest/"
elan run "$(cat proofs/lean-toolchain)" lean -DwarningAsError=true proofs/Workshop.lean
(cd "$dest" && java -Djava.io.tmpdir="$dest" -XX:+UseParallelGC -XX:ActiveProcessorCount=2 -Xmx512m -cp "$jar" tlc2.TLC -workers 2 -config Workshop.cfg Workshop.tla)
: "${CUT_PLANNING_PROOFS:?Set CUT_PLANNING_PROOFS to a build copy of bin-packing/proofs}"
cargo test -p cut-planning --locked --test lean_certificates -- --nocapture
