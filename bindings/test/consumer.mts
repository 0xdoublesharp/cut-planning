import native from '@0xdoublesharp/cut-planning';
import wasm from '@0xdoublesharp/cut-planning/nodejs';
import * as web from '@0xdoublesharp/cut-planning/web';

const problem = {
  sheets: [{name: 'sheet', width:2440, height:1220, kerf:3}],
  demands: [{name:'drawer',width:280,height:285,quantity:8,can_rotate:false}]
};
for (const api of [native,wasm,web]) {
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
  const paths: native.ContourPlan = api.planContours(machine,[{points:[[1,0],[4,0]],tools:[0]}]);
  if (paths.route.total_seconds !== 5) throw new Error('Invalid packed contour');
}
