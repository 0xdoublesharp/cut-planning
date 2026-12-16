import assert from 'node:assert/strict';
import {readFileSync, statSync} from 'node:fs';
import native, { solveWorkshop } from '@0xdoublesharp/cut-planning';

const problem = {
  sheets:[{name:'Birch',width:1209,height:600,kerf:3}],
  demands:[{name:'Panel',width:300,height:600,quantity:4,can_rotate:false}]
};
const expected = solveWorkshop(problem);
assert.equal(expected.steps.length, 3);
assert.equal(expected.best.solution.sheet_count, 1);
assert.equal(expected.best.plan.counts.initial_setups, 1);
assert.equal(expected.best.plan.counts.setup_changes, 0);
assert.deepEqual(expected.steps.map(step => step.setup.distance), [300, 300, 300]);
assert.match(native.renderSawGuide(expected,'mm'), /Pass 3 of 3/);
assert(Object.values(native).every(fn => typeof fn === 'function'));
console.log('Loaded native addon', process.platform, process.arch);
if (process.argv[2] === 'native') process.exit(0);

const name = '@0xdoublesharp/cut-planning-wasm';
const root = 'node_modules/' + name;
const bars = {stock:[{name:'Bar',length:100,kerf:2}],demands:[{name:'L',length:30,quantity:3}]};
const packed = {
  algorithm:'column_generation',exact:true,lower_bound:1,stock_count:1,total_waste:6,total_cost:1,
  layouts:[{stock_name:'Bar',stock_length:100,used_length:94,remaining_length:6,waste:6,cost:1,
    cuts: Array(3).fill({name:'L',length:30})}],
  stock_requirements:[{stock_name:'Bar',stock_length:100,usable_length:100,cost:1,available_quantity:null,
    used_quantity:1,required_quantity:1,additional_quantity_needed:0}],
  unplaced:[],metrics:{iterations:1,generated_patterns:0,enumerated_patterns:0,explored_states:0,notes:[]}
};
const best = expected.best;
const job = {problem, layouts:best.solution.layouts, stock_indices:best.stock_indices, demand_indices:best.demand_indices};
const machine = {tools:[{feed_per_minute:60,clearance:0}],rapid_per_minute:60,change_seconds:0,engage_seconds:0};
const straight = {points:[[0,0],[1,1],[4,4]],tools:[0]};
const diagonal = native.planContours(machine,[straight]);
assert(Math.abs(diagonal.paths[0].operation.distance - Math.hypot(4,4)) < 1e-12);
const names = Object.keys(native).sort();
if (process.env.WEBPACK_PATH) {
  const {bundle} = await import('./bundle.mjs');
  await bundle(process.cwd(), `
    import assert from 'node:assert/strict';
    import {plan1dCuts} from '${name}/one-d';
    import {planContours} from '${name}';
    import {planContours as planning} from '${name}/planning';
    import {planContours as sheets} from '${name}/two-d';
    assert.deepEqual(plan1dCuts(${JSON.stringify(bars)}, ${JSON.stringify(packed)}),
      ${JSON.stringify(native.plan1dCuts(bars,packed))});
    for (const plan of [planContours, planning, sheets]) {
      assert.deepEqual(plan(${JSON.stringify(machine)}, [${JSON.stringify(straight)}]), ${JSON.stringify(diagonal)});
    }
  `);
}
const sizes = {};
for (const variant of ['', '/one-d', '/two-d', '/planning']) {
  const bytes = root + variant + '/web/planner_bg.wasm';
  sizes[variant || '/full'] = statSync(bytes).size;
  const web = await import(name + variant + '/web');
  await web.default({module_or_path:readFileSync(bytes)});
  const node = (await import(name + variant + '/nodejs')).default;
  const bundled = await import(name + variant);
  const exposed = names.filter(fn => {
    if (variant === '/one-d') return fn.startsWith('plan1d');
    if (variant === '/two-d') return !fn.startsWith('plan1d') && !fn.includes('Irregular');
    if (variant === '/planning') return (fn.startsWith('plan') && !fn.includes('Irregular')) || fn === 'evaluateSawLayouts';
    return true;
  });
  for (const api of [web,node,bundled]) {
    assert.deepEqual(Object.keys(api).filter(key=>key!=='default').sort(),exposed);
    if (variant !== '/two-d') assert.deepEqual(api.plan1dCuts(bars,packed),native.plan1dCuts(bars,packed));
    if (variant !== '/one-d') {
      assert.deepEqual(api.planContours(machine,[straight]), diagonal);
      assert.deepEqual(api.plan2dSawCuts(job),native.plan2dSawCuts(job));
      assert.deepEqual(api.plan2dCuts(best.solution),native.plan2dCuts(best.solution));
      assert.throws(() => api.plan2dSawCuts({...job,stock_indices:[]}));
    }
    if (!variant || variant === '/two-d') assert.deepEqual(api.solveWorkshop(problem),expected);
  }
}
console.log('Browser WASM bytes', sizes);
assert(sizes['/planning'] < sizes['/two-d'] && sizes['/two-d'] < sizes['/full']);
assert(sizes['/one-d'] < sizes['/planning']);
await import('./consumer.mjs');
console.log('Packed TypeScript consumer and all 12 WASM entry points passed');
