import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { tmpdir } from 'node:os';
import { checkPlanner } from './roundtrip.cjs';
import { strips } from '../saw-plan-smoke.cjs';

const require = createRequire(import.meta.url);
const root = process.env.CUT_PLANNING_DIST;
const packing = require(process.env.BIN_PACKING_NODE);
const wasmPacking = require(process.env.BIN_PACKING_WASM);
const web = await import(pathToFileURL(join(root,'web.mjs')));
await web.default({module_or_path: await readFile(join(root,'web/planner_bg.wasm'))});
const machine = {
  tools: [{feed_per_minute: 60, clearance: 0}, {feed_per_minute: 120, clearance: 1}],
  rapid_per_minute: 60, change_seconds: 10, engage_seconds: 2,
};
const paths = [1, 2, 3].map(x => ({ tool: x === 2 ? 1 : 0, start: [x,0], end: [x,0], distance: 0 }));
const problem = {
  sheets: [{ name: 'stock', width: 7, height: 6, quantity: 1 }],
  demands: [{ name: 'part', width: 6, height: 3, quantity: 2, can_rotate: true }]
};
let expected;
for (const [runtime, solver, planner] of [
  ['native',packing,require(root)], ['wasm',wasmPacking,require(join(root,'nodejs.cjs'))],
  ['web',wasmPacking,web],
]) {
  checkPlanner({ ...solver, ...planner });
  const route = planner.planRoute(machine, paths);
  assert.deepEqual(route.order,[0,2,1]);
  assert.equal(route.total_seconds,20);
  const plan = planner.solveCnc(problem, machine, [paths]);
  assert.equal(plan.packing.solution.total_waste_area,6);
  assert.equal(plan.sheets[0].operations.length,6);
  assert.throws(() => planner.solveCnc(problem,machine,[paths],{}, {max_waste_area: 5}));
  assert.throws(() => planner.planRoute(machine, [{...paths[0],tool: 5}]));
  assert.throws(() => planner.planRoute({...machine,change_seconds: NaN}, paths), /finite/);
  assert.throws(() => planner.plan2dSawCuts(strips(), {weights:{cut: Object(Infinity)}}), /finite/);
  const job = strips();
  const evaluated = planner.evaluateSawLayouts(job);
  assert.deepEqual(evaluated.plan,planner.plan2dSawCuts(job));
  const saw = planner.solveSaw(job.problem);
  assert.equal(saw.plan.counts.cuts,3);
  const values = {plan, route, saw, evaluated};
  if (expected) assert.deepEqual(values, expected);
  else expected = values;
  console.log(runtime, 'planner contract passed');
}
let source = "import type * as API from " + JSON.stringify(join(root, 'web.mjs')) + ";\n";
for (const [name, type] of Object.entries({plan:'JobPlan',route:'Route',saw:'EvaluatedSawLayout2D'})) {
  source += 'const ' + name + ': API.' + type + ' = ' + JSON.stringify(expected[name]) + ';\n';
}
await writeFile(join(tmpdir(), 'cnc-types.mts'),source);
