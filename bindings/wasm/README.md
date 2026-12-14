<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning-wasm

Plan saw cuts and CNC routes in a browser, a worker or Node.js. The package
includes TypeScript declarations and needs no native addon.

```sh
npm install @0xdoublesharp/cut-planning-wasm
```

```js
import init, { solveWorkshop } from '@0xdoublesharp/cut-planning-wasm/two-d/web'

await init()
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
console.log(job.steps.length) // 3
```

| Import suffix | Use |
| --- | --- |
| Package root | All operations, including irregular contours |
| `/one-d` | Chop saw plans for packed bars |
| `/two-d` | Sheet layouts, saw guides, inventory and CNC routes |
| `/planning` | Schedule existing bars, layouts, operations and contours without layout search |

Use those paths directly with a bundler that imports WASM modules.
Append `/web` for async initialization or `/nodejs` for synchronous Node.js.
Load one variant per job. For example, a Node application with a layout can
use `require('@0xdoublesharp/cut-planning-wasm/planning/nodejs')`.

[Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [Native Node.js](https://www.npmjs.com/package/@0xdoublesharp/cut-planning) · [Saw and CNC benchmarks](https://github.com/0xdoublesharp/cut-planning#saw-and-cnc-benchmarks)
