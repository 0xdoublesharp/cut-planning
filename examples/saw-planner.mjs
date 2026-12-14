// Run after building bindings: node examples/saw-planner.mjs [native|wasm]
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const target = process.argv[2] ?? 'native';
const { solve2dIndexed } = require(process.env.BIN_PACKING_NODE || '@0xdoublesharp/bin-packing');
const dist = process.env.CUT_PLANNING_DIST;
const { plan2dSawCuts } = require(target === 'native'
  ? (dist ? dist + '/node' : '@0xdoublesharp/cut-planning')
  : (dist ? dist + '/wasm/nodejs.cjs' : '@0xdoublesharp/cut-planning-wasm/nodejs'));
const problem = {
  sheets: [{ name: 'plywood', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'panel', width: 300, height: 600, quantity: 4, can_rotate: false }],
};
const {solution, stock_indices, demand_indices} = solve2dIndexed(problem, {algorithm:'guillotine'});
const job = {problem, layouts: solution.layouts, stock_indices, demand_indices};
const plan = plan2dSawCuts(job, { objective: 'weighted_effort' });
console.log(JSON.stringify({ counts: plan.counts, effort: plan.effort_score, search: plan.search,
  operations: plan.operations }, null, 2));
