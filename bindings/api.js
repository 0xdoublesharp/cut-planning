// Shared implementation for the Node addon, Node WASM and browser WASM.
function createPlanner(planJson) {
  function call(payload) {
    const depths = new WeakMap();
    const input = JSON.stringify(payload, function (key, value) {
      const depth = (depths.get(this) ?? -1) + 1;
      if (depth > 128) throw new RangeError('input exceeds the supported JSON nesting depth');
      if (typeof value === 'number') {
        if (!Number.isFinite(value)) throw new RangeError('all numeric fields must be finite');
        if (['seed', 'max_waste_area'].includes(key) && !Number.isSafeInteger(value)) {
          throw new RangeError(key + ' must be a safe integer');
        }
      } else if (value && typeof value === 'object') {
        if (Object.prototype.toString.call(value) === '[object Number]') {
          throw new TypeError('numeric fields must be finite primitive numbers');
        }
        depths.set(value, depth);
      }
      return value;
    });
    return JSON.parse(planJson(input));
  }

  function plan1dCuts(problem, solution, options) {
    return call({ bars: { problem, solution, options: options ?? {} } });
  }
  function plan2dCuts(solution, options) {
    return call({ sheet: { solution, options: options ?? {} } });
  }
  function plan2dSawCuts(job, options) {
    return call({ saw: { job, options: options ?? {} } });
  }
  function evaluateSawLayouts(job, options) {
    return call({ evaluate: { job, options: options ?? {} } });
  }
  function solveSaw(problem, saw, options, limits) {
    return call({ solve_saw: { problem, options: options ?? {}, limits: limits ?? {}, saw: saw ?? {} } });
  }
  function planRoute(machine, operations) {
    return call({ route: { machine, operations } });
  }
  function solveCnc(problem, machine, templates, options, limits) {
    return call({ cnc: { problem, machine, templates, options: options ?? {}, limits: limits ?? {} } });
  }
  return {
    plan1dCuts, plan2dCuts, plan2dSawCuts, evaluateSawLayouts, solveSaw, planRoute, solveCnc,
    plan1d_cuts: plan1dCuts, plan2d_cuts: plan2dCuts,
  };
}
