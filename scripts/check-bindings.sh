#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${BIN_PACKING_NODE:?Set BIN_PACKING_NODE to the built Node package directory}"
: "${BIN_PACKING_WASM:?Set BIN_PACKING_WASM to the built Node WASM entry file}"
: "${TMPDIR:?Set TMPDIR to a writable test directory}"
if [[ ${1:-} != --skip-build ]]; then ./bindings/build.sh; fi
node bindings/test/contract.mjs
node examples/saw-planner.mjs native > /dev/null
node examples/saw-planner.mjs wasm > /dev/null
node bindings/test/saw-schedules.cjs > /dev/null
types_dir="$CUT_PLANNING_DIST/node_modules/@0xdoublesharp"
mkdir -p "$types_dir"
if [[ ! -e "$types_dir/bin-packing" ]]; then ln -s "$BIN_PACKING_NODE" "$types_dir/bin-packing"; fi
compiler=(tsc)
if [[ -n ${TSC_PATH:-} ]]; then compiler=(node "$TSC_PATH"); fi
"${compiler[@]}" --strict --noEmit --lib es2022,dom --module esnext --moduleResolution bundler \
  "$(node bindings/test/saw-types.mjs)" "$TMPDIR/cnc-types.mts"
