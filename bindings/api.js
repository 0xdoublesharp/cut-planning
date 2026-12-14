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
  function solveWorkshop(problem, workshop, options) {
    return call({ workshop: {problem, workshop: workshop ?? {}, options: options ?? {}} });
  }
  function solveWorkshopBySheetCount(problem, workshop, options, timing) {
    return call({ workshop_by_sheet_count: {problem, workshop: workshop ?? {}, options: options ?? {}, timing} });
  }
  function solveWithInventory(problem, inventory, workshop) {
    return call({ inventory: {problem, inventory, workshop: workshop ?? {}} });
  }
  function solveSpaced(problem, gaps, minimum = 0) {
    return call({ spaced: {problem, gaps, minimum} });
  }
  function planContours(machine, contours, profile) {
    return call({ contours: {machine, contours, profile: profile ?? {}} });
  }
  function planIrregular(problem, solution, machine, tools, scale = 1, profile) {
    return call({ nested: {problem, solution, machine, tools, scale, profile: profile ?? {}} });
  }
  function planRoute(machine, operations, profile) {
    return call({ route: { machine, operations, profile: profile ?? {} } });
  }
  function solveCnc(problem, machine, templates, options, limits, profile) {
    return call({ cnc: { problem, machine, templates, profile, options: options ?? {}, limits: limits ?? {} } });
  }
  function solveCncBySheetCount(problem, machine, templates, options, limits, profile) {
    return call({ cnc: { problem, machine, templates, profile, options: options ?? {}, limits: limits ?? {}, by_sheet_count: true } });
  }
  return {
    solveWorkshopBySheetCount, solveCncBySheetCount,
    solveWorkshop, renderSawGuide: typeof makeSawGuide === 'function' ? makeSawGuide : undefined, solveWithInventory, solveSpaced, planContours, planIrregular,
    plan1dCuts, plan2dCuts, plan2dSawCuts, evaluateSawLayouts, solveSaw, planRoute, solveCnc,
    plan1d_cuts: plan1dCuts, plan2d_cuts: plan2dCuts,
  };
}
