import {createRequire} from 'node:module';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {readFile} from 'node:fs/promises';
const require=createRequire(import.meta.url);
const root=process.env.CUT_PLANNING_DIST;
const web=await import(pathToFileURL(join(root,'wasm/web.mjs')));
await web.default({module_or_path:await readFile(join(root,'wasm/web/planner_bg.wasm'))});
const cases=[];
for(const [name,api] of [['native',require(join(root,'node'))],['wasm',require(join(root,'wasm/nodejs.cjs'))],['web',web]]) {
  const problem={sheets:[{name:'s',width:2440,height:1220,cost:1,quantity:1,kerf:3,edge_kerf_relief:false}],
    demands:[{name:'p',width:280,height:285,can_rotate:false,quantity:8}]};
  const stops={rip_fence:800,crosscut_stop:600};
  const {best,steps}=api.solveWorkshop(problem,{stops,saw:{objective:'fewest_cuts',min_usable_side:100}});
  const job={problem,stock_indices:best.stock_indices,demand_indices:best.demand_indices,layouts:best.solution.layouts};
  const valid={label:name+' plywood',dimension:'saw_plan',problem:{job,options:{machine:best.plan.machine,
    batch_across_sheets:best.plan.batch_across_sheets,min_usable_side:100}},solution:best.plan,steps,stops,accepted:true};
  const invalid=structuredClone(valid);
  invalid.label+=' wrong setting';
  invalid.accepted=false;
  invalid.solution.operations.find(op=>op.action.kind==='cut').action.setting++;
  cases.push(valid,invalid);
}
process.stdout.write(JSON.stringify(cases));
