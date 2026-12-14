// Keep Node startup, the Python bridge and independent replay out of the timers.
const assert = require('node:assert/strict');
const {join} = require('node:path');
const {createInterface} = require('node:readline');
const {replaySawJob} = require('../bindings/test/saw-replay.cjs');
const planner = require(join(process.env.CUT_PLANNING_DIST, 'node'));

function measure(fn) {
  const start = performance.now();
  const result = fn();
  return [result, performance.now() - start];
}

function run({machine, ops, problem, job}) {
  if (machine) {
    const [route, ms] = measure(() => planner.planRoute(machine, ops));
    return {ms, order:route.order, seconds:route.total_seconds};
  }
  // Use the same table saw, one open sheet, and identical scheduling weights.
  const timing = {
    vertical_per_minute:6000, horizontal_per_minute:4000, load_seconds:45,
    pass_seconds:1, initial_setup_seconds:5, setup_change_seconds:5, rotation_seconds:2, handling_seconds:1,
  };
  const [result, ms] = measure(() => job
    ? planner.evaluateSawLayouts(job)
    : planner.solveWorkshopBySheetCount(problem, {max_open_sheets:1}, {seed:0}, timing)[0]);
  assert(result, 'No feasible schedule');
  const {solution, plan, stock_indices, demand_indices} = result.best ?? result;
  assert.deepEqual(solution.unplaced, []);
  assert.equal(solution.sheet_count, solution.layouts.length);
  assert.equal(stock_indices.length, solution.layouts.length);
  solution.layouts.forEach(({width, height, placements}, sheet) => {
    const stock = problem.sheets[stock_indices[sheet]];
    assert.deepEqual([width, height], [stock.width, stock.height]);
    assert.equal(placements.length, demand_indices[sheet].length);
    placements.forEach((p, i) => {
      const part = problem.demands[demand_indices[sheet][i]];
      assert.equal(p.name, part.name);
      assert(!p.rotated || part.can_rotate);
      assert.deepEqual([p.width, p.height], p.rotated
        ? [part.height, part.width] : [part.width, part.height]);
    });
  });
  const ids = demand_indices.flat().sort((a,b) => a-b);
  assert.deepEqual(ids, problem.demands.map((_,i) => i));
  replaySawJob({problem, layouts:solution.layouts, stock_indices, demand_indices}, plan);
  let seconds = 45 * solution.sheet_count + plan.effort_score;
  for (const {action} of plan.operations) {
    if (action.kind !== 'cut') continue;
    const {from_x,from_y,to_x,to_y} = action.segment;
    seconds += 60 * (Math.abs(to_x-from_x)/4000 + Math.abs(to_y-from_y)/6000);
  }
  if (!job) assert(Math.abs(result.time.total_seconds-seconds) < 1e-7);
  return {ms, seconds, sheets:solution.sheet_count, cuts:plan.counts.cuts};
}

createInterface({input:process.stdin}).on('line', line => {
  try {
    console.log(JSON.stringify(run(JSON.parse(line))));
  } catch (err) {
    if (!/has no physical guillotine decomposition|no complete layout found/.test(err.message)) throw err;
    console.log(JSON.stringify({failure:err.message}));
  }
});
