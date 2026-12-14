// Redirect stdout to a file and open it offline.
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const {solveWorkshopBySheetCount, renderSawGuide} = require(process.env.CUT_PLANNING_DIST ? process.env.CUT_PLANNING_DIST + '/node' : '@0xdoublesharp/cut-planning');
// Example timing inputs. Replace these with measured values for the shop.
const timing = {
  vertical_per_minute: 6000, horizontal_per_minute: 4000, load_seconds: 45,
  pass_seconds: 1, initial_setup_seconds: 5, setup_change_seconds: 5,
  rotation_seconds: 2, handling_seconds: 1,
};
const [job] = solveWorkshopBySheetCount({
  sheets: [{name: 'Birch plywood', width: 2440, height: 1220, kerf: 3, quantity: 1}],
  demands: [{name: 'Drawer panel', width: 280, height: 285, quantity: 8, can_rotate: false}],
}, {stops:{rip_fence:800,crosscut_stop:600}, saw: {min_usable_side:100}}, {}, timing);
process.stdout.write(renderSawGuide(job, 'mm'));
