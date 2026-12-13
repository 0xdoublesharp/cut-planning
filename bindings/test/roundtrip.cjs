const assert = require('node:assert/strict');
const { smoke, mutationSmoke } = require('../saw-plan-smoke.cjs');
function checkPlanner(api) {
 const check = (ok, message) => assert.ok(ok, message);
 const mustReject = (fn, message) => assert.throws(fn, message);
 smoke(api);
 mutationSmoke(api);
  {
    const problem = {
      stock: [{ name: 'bar', length: 100, kerf: 2 }],
      demands: [
        { name: 'A', length: 30, quantity: 3 }
      ]
    };
    const solution = api.solve1d(problem, { algorithm: 'auto' });
    const plan = api.plan1dCuts(problem, solution);

    assert.ok(typeof plan.total_cost === 'number', 'total_cost should be a number');
    assert.ok(Array.isArray(plan.bar_plans), 'bar_plans should be an array');
    assert.ok(plan.bar_plans.length > 0, 'should have at least one bar plan');
    assert.equal(plan.preset, 'chop_saw', 'default preset should be chop_saw');
    assert.ok(typeof plan.effective_costs.cut_cost === 'number', 'effective_costs.cut_cost should be a number');
    assert.ok(Array.isArray(plan.bar_plans[0].steps), 'steps should be an array');
  }
  {
    const solution = api.solve2d(
      {
        sheets: [{ name: 'plywood', width: 10, height: 5 }],
        demands: [{ name: 'panel', width: 5, height: 5, quantity: 2, can_rotate: false }]
      },
      { algorithm: 'guillotine' }
    );
    const plan = api.plan2dCuts(solution);

    assert.ok(typeof plan.total_cost === 'number', 'total_cost should be a number');
    assert.ok(Array.isArray(plan.sheet_plans), 'sheet_plans should be an array');
    assert.ok(plan.sheet_plans.length > 0, 'should have at least one sheet plan');
    assert.equal(plan.preset, 'table_saw', 'default preset should be table_saw');
  }
  {
    const part={name:'a',width:2,height:2,x:0,y:0,rotated:false};
    for(const placements of [[{...part,x:999}],[part,{...part,x:1,y:1}]]) {
      const invalid={layouts:[{sheet_name:'s',width:10,height:10,placements}]};
      for(const preset of ['table_saw','cnc_router']) {
        mustReject(()=>api.plan2dCuts(invalid,{preset}),'impossible cut layout must fail');
      }
    }
    const problem={sheets:[{name:'large',width:1000000,height:1000000}],demands:[{name:'p',width:1,height:1,quantity:1,can_rotate:false}]};
    const solution=api.solve2d(problem,{algorithm:'guillotine'});
    check(solution.total_sum_sq_usable_drop_areas>1e21,'large metric fixture');
    check(api.plan2dCuts(solution).sheet_plans.length===1,'large solve-to-cut roundtrip');
  }
}
module.exports = { checkPlanner };
