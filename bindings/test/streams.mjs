import assert from 'node:assert/strict';

export function checkStreams(planner, solver, machine) {
  const problem = {
    sheets:[{name:'stock', width:6, height:3, quantity:2}],
    demands:[{name:'panel', width:6, height:3, quantity:2, can_rotate:false}],
  };
  const template = Array.from({length:300}, (_, i) => ({
    tool:i % 2, start:[0,0], end:[1,0], distance:1, after:i ? [i-1] : [],
  }));
  const profile = {mounted_tool:1, load_seconds:7};
  // Tool 1 has clearance 1. A single panel fits exactly on each sheet.
  const args = [problem, machine, [template], {}, {}, profile];
  const collected = planner.solveCnc(...args);
  assert.equal(collected.sheets.length, 2);
  const budget = {max_output_operations:599};
  assert.throws(() => planner.solveCnc(...args, budget));
  assert.throws(() => planner.solveCncBySheetCount(...args, budget));
  assert.throws(() => planner.startCnc(...args, {cache_bytes:2 ** 54}), /safe integer/);
  assert.throws(() => planner.startCnc(problem, machine, [[{...template[0],tool:2}]]));

  const a = planner.startCnc(...args, budget);
  const b = planner.startCnc(...args, {cache_bytes:0});
  const summary = a.summary();
  assert.equal(summary.sheet_count, 2);
  assert.equal(summary.operation_count, 600);
  assert.equal(summary.total_seconds, collected.total_seconds);
  assert.equal(a.delivered, 0);
  assert.equal(a.status, 'ready');
  const first = a.nextSheet();
  assert.equal(first.sheet_index, 0);
  assert.equal(first.stock_index, 0);
  assert.deepEqual(first.layout, collected.packing.solution.layouts[0]);
  assert.deepEqual(first.plan, collected.sheets[0]);
  assert.deepEqual(first.demand_indices, [0]);
  assert.deepEqual(first.copy_indices, [0]);
  assert.deepEqual(b.nextSheet(), first);
  b.cancel();
  b.dispose();
  assert.equal(b.status, 'cancelled');
  assert.throws(() => b.nextSheet(), /cancelled/);
  const [last] = a;
  assert.deepEqual(last.plan, collected.sheets[1]);
  assert.deepEqual(last.copy_indices, [1]);
  assert.equal(a.delivered, 2);
  assert.equal(a.status, 'completed');
  assert.equal(a.nextSheet(), null);
  a.dispose();
  assert.deepEqual(a.summary(), summary);
  const early = planner.startCnc(...args);
  assert.throws(() => {
    for (const sheet of early) throw new Error('stop at sheet ' + sheet.sheet_index);
  }, /stop at sheet 0/);
  assert.equal(early.status, 'cancelled');
  assert.equal(early.delivered, 1);

  const square = {components:[{exterior:{kind:'polygon',vertices:[
    {x:0,y:0},{x:10,y:0},{x:10,y:10},{x:0,y:10}
  ]}}]};
  const nest = {bins:[{name:'sheet',shape:square,quantity:2}],
    demands:[{name:'panel',shape:square,quantity:2}]};
  const nestedArgs = [nest,solver.solveIrregular(nest),machine,[[0]],1,profile];
  const nested = planner.startIrregular(...nestedArgs);
  assert.equal(nested.summary().sheet_count, 2);
  assert.deepEqual([...nested], planner.planIrregular(...nestedArgs));
  assert.equal(nested.status, 'completed');

  const disk = {bins:nest.bins,demands:[{name:'disk',quantity:1,
    shape:{components:[{exterior:{kind:'circle',center:{x:0,y:0},radius:2}}]}}]};
  const diskArgs = [disk,solver.solveIrregular(disk),machine,[[0]]];
  const precise = planner.planIrregularPrecise(...diskArgs, {origin:[20,20], y_down:true});
  const preciseStream = planner.startIrregularPrecise(...diskArgs, {origin:[20,20], y_down:true});
  assert.deepEqual([...preciseStream], precise);
  assert.equal(preciseStream.status, 'completed');
  const [path] = precise[0].paths;
  assert(path.start.x < 0);
  assert.equal(path.segments[0].kind, 'arc');
  assert.equal(path.segments[0].clockwise, true);
  assert.deepEqual(path.segments[0].end, path.start);
  assert(Math.abs(path.distance - 4 * Math.PI) < 1e-10);
  assert.deepEqual(path.source_segments, [0]);
  const [flat] = planner.planIrregularPrecise(...diskArgs, {linearize:true,max_deviation:0.01});
  assert(flat.paths[0].segments.every(s => s.kind === 'line'));
  assert(flat.paths[0].distance < path.distance);
  assert.throws(() => planner.planIrregularPrecise(...diskArgs, {linearize:true,max_deviation:0}));

  // Valid source contact on a diagonal must survive unit conversion. Routing
  // the frame's pocket first would release the nested part prematurely.
  const polygon = points => ({kind:'polygon',vertices:points.map(([x,y])=>({x,y}))});
  const frame = {components:[{...square.components[0],holes:[polygon([[1,1],[9,1],[1,9]])]}]};
  const pocketJob = {bins:[{name:'stock',shape:square,quantity:1}],demands:[
    {name:'frame',quantity:1,shape:frame},
    {name:'insert',quantity:1,shape:{components:[{exterior:polygon([[3,5],[2,3],[3,3]])}]}},
  ]};
  const pocketLayout = solver.solveIrregular(pocketJob);
  Object.assign(pocketLayout.layouts[0].placements.find(p=>p.demand_index===1), {x:0,y:2});
  const [pocket] = planner.planIrregularPrecise(pocketJob,pocketLayout,machine,[[0],[0]],{output_unit:'inch'});
  assert.deepEqual(pocket.paths[0].after,[2]);
  assert.deepEqual(pocket.route.order,[2,0,1]);

  const box = (w,h=w) => ({components:[{exterior:polygon([[0,0],[w,0],[w,h],[0,h]])}]});
  const converted = (stock,part,quantity,settings,tool=0,tool_clearances) => {
    const job = {bins:[{name:'stock',shape:stock,quantity:1}],
      demands:[{name:'part',shape:part,quantity}]};
    const sol = solver.solveIrregular(job,settings);
    return planner.planIrregularPrecise(job,sol,machine,[[tool]],
      {output_unit:'inch',linearize:true,max_deviation:0.01,tool_clearances});
  };
  assert.equal(converted(box(20),box(18),1,{bin_spacing:1})[0].paths.length,1);
  assert.equal(converted(box(101,50),box(50),2,{item_spacing:1})[0].paths.length,2);
  assert.equal(converted(box(100),box(10),2,{item_spacing:25.4},1)[0].paths.length,2);
  assert.throws(()=>converted(box(100),box(10),2,{item_spacing:25.399},1),/clearance/);
  assert.equal(converted(box(100),box(10),2,{item_spacing:3.175},0,[0.125,1])[0].paths.length,2);
  assert.throws(()=>converted(box(100),box(10),2,{item_spacing:3.174},0,[0.125,1]),/clearance/);
  return {first, summary, precise};
}
