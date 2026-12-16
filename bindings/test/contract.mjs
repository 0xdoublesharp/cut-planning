import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { tmpdir } from 'node:os';
import { checkPlanner } from './roundtrip.cjs';
import { replaySawJob } from './saw-replay.cjs';
import { strips } from '../saw-plan-smoke.cjs';
import { checkStreams } from './streams.mjs';

const require = createRequire(import.meta.url);
const root = process.env.CUT_PLANNING_DIST;
const packing = require(process.env.BIN_PACKING_NODE);
const wasmPacking = require(process.env.BIN_PACKING_WASM);
const web = await import(pathToFileURL(join(root,'wasm/web.mjs')));
await web.default({module_or_path: await readFile(join(root,'wasm/web/planner_bg.wasm'))});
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
  ['native',packing,require(join(root,'node'))], ['wasm',wasmPacking,require(join(root,'wasm/nodejs.cjs'))],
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
  const workshop = planner.solveWorkshop(job.problem);
  const byCount = planner.solveWorkshopBySheetCount(job.problem, {limits:{max_sheet_count:1}});
  assert.deepEqual(byCount,[workshop]);
  const timing = {vertical_per_minute:600, horizontal_per_minute:900, load_seconds:30, pass_seconds:2,
    initial_setup_seconds:1, setup_change_seconds:4, rotation_seconds:0, handling_seconds:0};
  const [timed] = planner.solveWorkshopBySheetCount(job.problem, {}, {}, timing);
  assert.deepEqual(timed.time, {feed_seconds:180,action_seconds:7,load_seconds:30,total_seconds:217});
  assert.match(planner.renderSawGuide(timed), /Estimated time 3 min 37 s/);
  assert.doesNotMatch(planner.renderSawGuide(workshop), /Estimated time/);
  assert.throws(()=>planner.solveWorkshopBySheetCount(job.problem,{},{},{...timing,vertical_per_minute:0}));
  assert.throws(()=>planner.solveWorkshopBySheetCount(job.problem,{limits:{max_sheet_count:0}}));
  const {best, steps} = workshop;
  assert.equal(steps.length, workshop.pass_lower_bound);
  assert.equal(steps[1].repeat_setting, true);
  assert.equal(steps[0].input.label, 'S1');
  replaySawJob({...job,layouts:best.solution.layouts, demand_indices:best.demand_indices, stock_indices:best.stock_indices},
    best.plan, {objective:'fewest_cuts',batch_across_sheets:best.plan.batch_across_sheets});
  for (const step of steps) {
    const op = best.plan.operations[step.operation_id];
    assert.deepEqual(op.workpiece,step.input.id);
    assert.deepEqual(op.action.children,step.outputs.map(o=>o.id));
    assert.equal(op.action.setting,step.setup.distance);
    for (const child of step.outputs) if (child.next_pass != null) {
      assert.deepEqual(steps[child.next_pass-1].input.id,child.id);
    }
  }
  const inventory = planner.solveWithInventory(job.problem, {
    material:{grade:'A',thickness:18,grain:'x'},kerf:3,available:[],next_id:1
  });
  assert.deepEqual(inventory.consumed,[]);
  const material = {grade:'A', thickness:18, grain:'x'};
  const recovered = planner.solveWithInventory({sheets:[], demands:strips(1).problem.demands}, {
    material, kerf:3, next_id:2,
    available:[301,340].map((width,id) => ({id, material, width, height:600}))
  });
  assert.deepEqual(recovered.consumed,[1]);
  assert.equal(recovered.available[0].id,0);
  const spaced = planner.solveSpaced(job.problem,[{left:3,right:3}]);
  assert.equal(spaced.solution.sheet_count,1);
  assert.throws(()=>planner.solveSpaced(job.problem,[]));
  assert.throws(()=>planner.solveWorkshop(job.problem,{max_layouts:0}));
  const edge = {tools:[0,1],points:[[1,0],[9,0]],reversible:true,common_line:'one'};
  const contours = planner.planContours(machine,[edge,edge],{mounted_tool:1,load_seconds:4,rapid_acceleration:1});
  assert.equal(contours.saved_distance,8);
  assert.equal(contours.paths[0].operation.tool,1);
  assert.equal(contours.route.total_seconds,12);
  const calibrated = planner.solveCnc(problem,machine,[paths],{},{},{load_seconds:20});
  const cncByCount = planner.solveCncBySheetCount(problem,machine,[paths],{},{max_waste_area:6},{load_seconds:20});
  assert.deepEqual(cncByCount,[calibrated]);
  assert.throws(()=>planner.solveCncBySheetCount(problem,machine,[paths],{}, {max_waste_area:5}));
  assert.equal(calibrated.total_seconds,plan.total_seconds+20);
  const square = width => ({components:[{exterior:{kind:'polygon',vertices:[
    {x:0,y:0},{x:width,y:0},{x:width,y:width},{x:0,y:width}
  ]}}]});
  const shape = {bins:[{name:'sheet',shape:square(30)}],demands:[{name:'part',quantity:1,shape:square(10)}]};
  const nested = planner.planIrregular(shape,solver.solveIrregular(shape),machine,[[0]]);
  assert.equal(nested[0].plan.paths[0].operation.distance,40);
  const batch = {bins:[{name:'sheet',shape:square(500),quantity:1}],
    demands:[{name:'plate',quantity:2500,shape:square(10)}]};
  const [dense] = planner.planIrregular(batch,solver.solveIrregular(batch),machine,[[0]]);
  assert.equal(dense.plan.paths.length,2500);
  assert.equal(new Set(dense.plan.route.order).size,2500);
  assert.equal(dense.plan.route.exact_order,false);
  const bulk = {sheets:[{name:'stock',width:500,height:500,quantity:1}],
    demands:[{name:'part',quantity:2500,width:10,height:10,can_rotate:false}]};
  assert.equal(planner.solveCnc(bulk,machine,[[paths[0]]]).sheets[0].route.order.length,2500);
  const unsafe = structuredClone(workshop);
  unsafe.best.solution.layouts[0].sheet_name='<img onerror="broken">';
  const html = planner.renderSawGuide(unsafe, '</script><img>');
  assert(!html.includes('<img'));
  assert(html.includes('Keep <b>Rip fence'));
  const values = {plan, route, saw, evaluated, workshop, inventory, spaced, contours, calibrated, nested,
    ...checkStreams(planner, solver, machine)};
  if (expected) {
    // Platform hypot implementations can round a signed diagonal differently.
    // Keep path geometry, provenance, ordering and discrete fields exact.
    const actual = values.precise[0].route;
    const reference = expected.precise[0].route;
    for (const field of ['rapid_distance', 'rapid_seconds', 'total_seconds']) {
      assert(Math.abs(actual[field] - reference[field]) <=
        4 * Number.EPSILON * Math.max(1, Math.abs(reference[field])), field);
      actual[field] = reference[field];
    }
    assert.deepEqual(values, expected);
  } else expected = values;
  console.log(runtime, 'planner contract passed');
}
const declarations = await readFile(join(root,'node/index.d.ts'),'utf8');
const names = [...declarations.matchAll(/export (?:declare )?function (\w+)\(/g)].map(m=>m[1]).sort();
assert.deepEqual(Object.keys(require(join(root,'node'))).sort(),names);
assert.deepEqual(Object.keys(web).filter(k=>k!=='default').sort(),names);
let source = "import type * as API from " + JSON.stringify(join(root, 'wasm/web.mjs')) + ";\n";
for (const [name, type] of Object.entries({plan:'JobPlan',route:'Route',saw:'EvaluatedSawLayout2D', workshop:'WorkshopPlan', inventory:'InventoryPlan', contours:'ContourPlan',nested:'NestedSheet[]',
  first:'PlannedSheet',summary:'CncSummary',precise:'PrecisionSheet[]'})) {
  source += 'const ' + name + ': API.' + type + ' = ' + JSON.stringify(expected[name]) + ';\n';
}
await writeFile(join(tmpdir(), 'cnc-types.mts'),source);
