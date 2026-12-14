#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${TMPDIR:?Set TMPDIR to a disposable build directory}"
: "${CUT_PLANNING_PROOFS:?Set CUT_PLANNING_PROOFS to a build copy of bin-packing/proofs}"
jar="${TLA2TOOLS:-$HOME/.local/share/tla2tools/tla2tools.jar}"
[[ -f "$jar" ]] || { echo "Set TLA2TOOLS to tla2tools.jar" >&2; exit 1; }
dest=$(mktemp -d "$TMPDIR/workshop.XXXXXXXX")
cp proofs/{Workshop.tla,Workshop.cfg,Cutting.tla,CutTrace.tla} "$dest/"
pin=$(cat proofs/lean-toolchain)
tlc_model() {
  (cd "$dest" && java -Djava.io.tmpdir="$dest" -XX:+UseParallelGC -XX:ActiveProcessorCount=2 \
    -Xmx512m -cp "$jar" tlc2.TLC -workers 2 -config "$1.cfg" "$1.tla")
}
lean_check() {
  (cd "$CUT_PLANNING_PROOFS" && elan run "$pin" lake env lean --run "$1")
}
elan run "$pin" lean -DwarningAsError=true proofs/Workshop.lean
python3 -B scripts/check-remnant.py
(cd "$dest" && tlapm --threads 2 Cutting.tla)
tlc_model Workshop
CUT_PLANNING_TRACE="$dest/cabinet.json" cargo test -p cut-planning --locked --test lean_certificates -- --nocapture
if [[ -n ${CUT_PLANNING_DIST:-} ]]; then
  node bindings/test/lean.mjs > "$dest/bindings.json"
  lean_check Check.lean < "$dest/bindings.json"
fi
python3 -B scripts/cut-traces.py "$dest"
lean_check "$PWD/proofs/Cutting.lean" < "$dest/checks.json"
cat > "$dest/CutTrace.cfg" <<CFG
CONSTANT File = "$dest/traces.json"
SPECIFICATION Spec
INVARIANTS Balance NoRepeat Verdict
PROPERTY Completion
CHECK_DEADLOCK FALSE
CFG
tlc_model CutTrace
