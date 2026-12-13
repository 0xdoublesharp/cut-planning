// Redirect stdout to a file and open it offline.
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const {solveWorkshop, renderSawGuide} = require(process.env.CUT_PLANNING_DIST);
const job = solveWorkshop({
  sheets: [{name: 'Birch plywood', width: 2440, height: 1220, kerf: 3, quantity: 1}],
  demands: [{name: 'Drawer panel', width: 280, height: 285, quantity: 8, can_rotate: false}],
}, {stops:{rip_fence:800,crosscut_stop:600}, saw: {objective:'fewest_cuts', min_usable_side:100}});
process.stdout.write(renderSawGuide(job, 'mm'));
