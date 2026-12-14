#!/usr/bin/env bash
# Both packages are local. Send artifacts to the caller's build directory.
set -euo pipefail
: "${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to an absolute build directory}"
: "${CUT_PLANNING_DIST:?Set CUT_PLANNING_DIST to an absolute output directory}"
out="$CUT_PLANNING_DIST"
[[ "$out" = /* && "$CARGO_TARGET_DIR" = /* ]] || { echo "Absolute paths required" >&2; exit 1; }
cd "$(dirname "$0")/.."
profile=${PROFILE:-release}
case "$profile" in
  release) args=(--release) ;;
  debug) args=() ;;
  *) echo 'PROFILE must be release or debug' >&2; exit 1 ;;
esac
case "$(uname -s)" in
  Darwin) native=libcut_planning_js.dylib ;;
  Linux) native=libcut_planning_js.so ;;
  MINGW*|MSYS*) native=cut_planning_js.dll ;;
  *) echo 'Unsupported Node addon platform' >&2; exit 1 ;;
esac
cargo build -p cut-planning-js --locked "${args[@]}"
cargo build -p cut-planning-js --locked --target wasm32-unknown-unknown "${args[@]}"
mkdir -p "$out"
cp "$CARGO_TARGET_DIR/$profile/$native" "$out/cut_planning_js.node"
for target in nodejs web; do
  "${WASM_BINDGEN:-wasm-bindgen}" --target "$target" --out-dir "$out/$target" --out-name planner \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/$profile/cut_planning_js.wasm"
done
cp bindings/package.json LICENSE "$out/"
# The planner embeds its packing kernel. Bundle the matching declarations too.
cp ../bin-packing/bindings/node/wrapper.d.ts "$out/packing.d.ts"
sed 's|@0xdoublesharp/bin-packing|./packing.js|g' bindings/index.d.ts > "$out/index.d.ts"
for name in index nodejs; do
  entry='./cut_planning_js.node'
  if [[ $name == nodejs ]]; then entry='./nodejs/planner.js'; fi
  {
    cat bindings/{api,guide}.js
    echo "module.exports = createPlanner(require('$entry').planJson);"
  } > "$out/$name.cjs"
done
echo '{"type":"module"}' > "$out/web/package.json"
{
  cat bindings/{api,guide}.js
  cat <<'JS'
import init, { planJson } from './web/planner.js';
export default init;
export const {
  solveWorkshopBySheetCount, solveCncBySheetCount,
  solveWorkshop, renderSawGuide, solveWithInventory, solveSpaced, planContours, planIrregular,
  plan1dCuts, plan2dCuts, plan2dSawCuts, evaluateSawLayouts, solveSaw, planRoute, solveCnc,
  plan1d_cuts, plan2d_cuts,
} = createPlanner(planJson);
JS
} > "$out/web.mjs"
printf "%s\n" "export * from './index.js';" "export { default } from './web/planner.js';" > "$out/web.d.mts"
