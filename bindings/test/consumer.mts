import native from '@0xdoublesharp/cut-planning';
import wasm from '@0xdoublesharp/cut-planning-wasm/nodejs';
import * as web from '@0xdoublesharp/cut-planning-wasm/web';

import * as bundles from '@0xdoublesharp/cut-planning-wasm';
import * as sheets from '@0xdoublesharp/cut-planning-wasm/two-d';
import * as bars from '@0xdoublesharp/cut-planning-wasm/one-d/web';
import plans from '@0xdoublesharp/cut-planning-wasm/planning/nodejs';

// @ts-expect-error A planning-only module cannot run the packing search.
plans.solveWorkshop;
// @ts-expect-error Bars do not have a sheet planner.
bars.plan2dCuts;
// @ts-expect-error The planning-only package excludes candidate search.
plans.startCnc;
// @ts-expect-error Irregular geometry is available in the full package.
sheets.planIrregularPrecise;
// @ts-expect-error Sheet-only variants do not plan bars.
sheets.plan1dCuts;

const problem = {
  sheets: [{name: 'sheet', width:2440, height:1220, kerf:3}],
  demands: [{name:'drawer',width:280,height:285,quantity:8,can_rotate:false}]
};
for (const api of [native,wasm,web,bundles,sheets]) {
  const job: native.WorkshopPlan = api.solveWorkshop(problem, {
    saw: {objective:'fewest_cuts'}, stops:{rip_fence:800,crosscut_stop:600}
  });
  if (job.steps.length !== 9 || job.pass_lower_bound !== 9 ||
      job.steps.some(s => s.setup.distance > (s.setup.kind === 'rip_fence' ? 800 : 600)) ||
      !api.renderSawGuide(job,'mm').includes('Pass 9 of 9')) throw new Error('Invalid packed guide');
  const machine = {tools:[{feed_per_minute:60,clearance:1}],rapid_per_minute:60,change_seconds:10,engage_seconds:1};
  const cuts: native.WorkshopPlan[] = api.solveWorkshopBySheetCount(problem);
  const jobs: native.JobPlan[] = api.solveCncBySheetCount(problem, machine, [[{tool:0,start:[0,0],end:[1,0],distance:1}]]);
  if (cuts[0].best.solution.sheet_count !== 1 || jobs[0].packing.solution.sheet_count !== 1) throw new Error('Missing sheet plan');
  const stream: native.SheetStream<native.PlannedSheet, native.CncSummary> =
    api.startCnc(problem, machine, [[{tool:0,start:[0,0],end:[1,0],distance:1}]], null, null, null, {cache_bytes:0});
  if (stream.summary().operation_count !== 8) throw new Error('Missing CNC operation');
  for (const sheet of stream) if (sheet.plan.operations.length !== 8) throw new Error('Wrong sheet');
  stream.dispose();
  const paths: native.ContourPlan = api.planContours(machine,[{points:[[1,0],[4,0]],tools:[0]}]);
  if (paths.route.total_seconds !== 5) throw new Error('Invalid packed contour');
}
