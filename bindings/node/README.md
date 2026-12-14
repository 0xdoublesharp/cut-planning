<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning

Build a saw schedule or route CNC operations in Node.js. The package includes
TypeScript declarations. Leave optional dependencies enabled so npm can select
the native binary for macOS, glibc Linux or Windows on x64 or ARM64.

```sh
npm install @0xdoublesharp/cut-planning
```

```js
const { solveWorkshop, renderSawGuide } = require('@0xdoublesharp/cut-planning')
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
require('node:fs').writeFileSync('cuts.html', renderSawGuide(job, 'mm'))
```

[Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [WebAssembly](https://www.npmjs.com/package/@0xdoublesharp/cut-planning-wasm) · [Saw and CNC benchmarks](https://github.com/0xdoublesharp/cut-planning#saw-and-cnc-benchmarks)
