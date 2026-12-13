#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CUT_PLANNING_DIST:?Build the package first}"
: "${TMPDIR:?Use a disposable directory}"
consumer=$(mktemp -d "$TMPDIR/consumer.XXXXXXXX")
export npm_config_cache="$consumer/npm-cache"
(cd "$CUT_PLANNING_DIST" && npm pack --offline --ignore-scripts --silent --pack-destination "$consumer")
mkdir -p "$consumer/node_modules/@0xdoublesharp/cut-planning"
tar -xzf "$consumer"/*.tgz -C "$consumer/node_modules/@0xdoublesharp/cut-planning" --strip-components=1
cp bindings/test/consumer.mts "$consumer/"
compiler=(tsc)
if [[ -n ${TSC_PATH:-} ]]; then compiler=(node "$TSC_PATH"); fi
cd "$consumer"
"${compiler[@]}" --strict --lib es2022,dom --target es2022 --module nodenext consumer.mts
node --input-type=module <<'JS'
import {readFile} from 'node:fs/promises';
import init from '@0xdoublesharp/cut-planning/web';
await init({module_or_path: await readFile('node_modules/@0xdoublesharp/cut-planning/web/planner_bg.wasm')});
await import('./consumer.mjs');
JS
