// Two compensated profiles approved for one shared edge. Compare against
// continuous loops, including the additional engagement on the shared path.
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { planContours } = require(process.env.CUT_PLANNING_DIST ? process.env.CUT_PLANNING_DIST + '/node' : '@0xdoublesharp/cut-planning');
const machine = {
  rapid_per_minute:12000, engage_seconds:1, change_seconds:6,
  tools:[{feed_per_minute:1000,clearance:0},{feed_per_minute:650,clearance:0}],
};
const profile = {rapid_acceleration:800,load_seconds:15,mounted_tool:1};
const pockets = [120,420].map(x => ({
  tools:[1], closed:true,
  points:[[x,50],[x+50,50],[x+50,85],[x+20,85],[x+20,110],[x,110]],
}));
const outside = [
  [[300,0],[0,0],[0,180],[300,180]],
  [[300,0],[600,0],[600,180],[300,180]],
];
const loops = outside.map(points=>({points,tools:[0],closed:true,after:[0,1]}));
const seam = {points:[[300,0],[300,180]],tools:[0],common_line:'center',reversible:true,after:[0,1]};
const open = outside.map(points=>({points,tools:[0],reversible:true,after:[2,3]}));
const original = planContours(machine,[...pockets,...loops],profile);
const shared = planContours(machine,[...pockets,seam,seam,...open],profile);
if (shared.saved_distance !== 180 || shared.route.total_seconds >= original.route.total_seconds) {
  throw new Error('Shared path did not improve this job');
}
for (const job of [original,shared]) console.log({
  paths:job.paths.length,
  distance:job.paths.reduce((n,p)=>n+p.operation.distance,0),
  seconds:job.route.total_seconds,
  tool_changes:job.route.tool_changes,
});
