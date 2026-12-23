// Shared implementation for the Node addon, Node WASM and browser WASM.
const SAFE_INT_KEYS = new Set([
  'seed', 'max_waste_area', 'cache_bytes', 'max_output_operations',
  'max_output_prerequisites', 'max_sheet_count', 'max_states', 'beam_width',
  'baseline_max_states', 'max_layouts', 'max_open_sheets', 'max_staged_pieces',
  'max_candidate_solves', 'max_future_parts', 'quantity', 'min_usable_side',
  'next_id', 'id', 'scale',
]);

function createPlanner(planJson, SheetCursor) {
  // JSON would turn NaN into null and boxed numbers into plain ones. Check the
  // input first because a replacer callback is several times slower.
  function check(value, key, depth) {
    if (depth >= 128) throw new RangeError('input exceeds the supported JSON nesting depth');
    if (typeof value === 'number') {
      if (!Number.isFinite(value)) throw new RangeError('all numeric fields must be finite');
      if (SAFE_INT_KEYS.has(key) && !Number.isSafeInteger(value)) {
        throw new RangeError(key + ' must be a safe integer');
      }
      return;
    }
    if (!value || typeof value !== 'object') return;
    if (typeof value.toJSON === 'function') {
      const json = value.toJSON(key);
      if (json !== value) return check(json, key, depth);
    }
    if (Array.isArray(value)) {
      for (let i = 0; i < value.length; i++) {
        const item = value[i];
        if (typeof item !== 'number' || !Number.isFinite(item) || depth === 127) check(item, '', depth + 1);
      }
      return;
    }
    if (Object.prototype.toString.call(value) === '[object Number]') {
      throw new TypeError('numeric fields must be finite primitive numbers');
    }
    for (const name of Object.keys(value)) check(value[name], name, depth + 1);
  }

  function encode(payload) {
    check(payload, '', 0);
    return JSON.stringify(payload);
  }

  function call(payload) {
    return JSON.parse(planJson(encode(payload)));
  }

  // Capture only the cursor and compact metadata, never the original job or prior sheets.
  function stream(cursor) {
    let status = 'ready';
    let delivered = 0;
    let metadata, count;
    function finish(reason) {
      if (!cursor) return;
      status = reason;
      const owner = cursor;
      cursor = null;
      if (owner.free) owner.free(); // wasm-bindgen
      else owner.close(); // Node-API
    }
    try {
      metadata = cursor.summary();
      count = JSON.parse(metadata).sheet_count;
      if (count === 0) finish('completed');
    } catch (error) {
      finish('failed');
      throw error;
    }
    function nextSheet() {
      if (status === 'completed') return null;
      if (!cursor) throw new Error('Sheet stream ' + status);
      try {
        const sheet = JSON.parse(cursor.pull());
        if (sheet === null) throw new Error('Sheet stream ended before the expected sheet count');
        if (++delivered === count) finish('completed');
        return sheet;
      } catch (error) {
        finish('failed');
        throw error;
      }
    }
    const cancel = () => finish('cancelled');
    return {
      summary: () => JSON.parse(metadata),
      get status() { return status; },
      get delivered() { return delivered; },
      nextSheet, cancel, dispose: cancel,
      ...(typeof Symbol.dispose === 'symbol' ? { [Symbol.dispose]: cancel } : {}),
      *[Symbol.iterator]() {
        try {
          while (status !== 'completed') yield nextSheet();
        } finally {
          cancel();
        }
      },
    };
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
  function solveSpaced(problem, gaps, minimum) {
    return call({ spaced: {problem, gaps, minimum: minimum ?? 0} });
  }
  function planContours(machine, contours, profile) {
    return call({ contours: {machine, contours, profile: profile ?? {}} });
  }
  function planIrregular(problem, solution, machine, tools, scale, profile) {
    return call({ nested: {problem, solution, machine, tools, scale: scale ?? 1, profile: profile ?? {}} });
  }
  function startIrregular(problem, solution, machine, tools, scale, profile) {
    return stream(new SheetCursor(encode({ nested: {problem, solution, machine, tools, scale: scale ?? 1, profile: profile ?? {}} })));
  }
  function preciseJob(problem, solution, machine, tools, precision, profile) {
    return { precise: {problem, solution, machine, tools, precision: precision ?? {}, profile: profile ?? {}} };
  }
  function planIrregularPrecise(...args) {
    return call(preciseJob(...args));
  }
  function startIrregularPrecise(...args) {
    return stream(new SheetCursor(encode(preciseJob(...args))));
  }
  function planRoute(machine, operations, profile) {
    return call({ route: { machine, operations, profile: profile ?? {} } });
  }
  function cncJob(problem, machine, templates, options, limits, profile, config) {
    return { problem, machine, templates, profile, options: options ?? {}, limits: limits ?? {}, config: config ?? {} };
  }
  function startCnc(...args) {
    return stream(new SheetCursor(encode({cnc: cncJob(...args)})));
  }
  function solveCnc(...args) {
    return call({cnc: cncJob(...args)});
  }
  function solveCncBySheetCount(...args) {
    return call({cnc: {...cncJob(...args), by_sheet_count: true}});
  }
  return {
    solveWorkshopBySheetCount, solveCncBySheetCount, startCnc, startIrregular, planIrregularPrecise, startIrregularPrecise,
    solveWorkshop, renderSawGuide: typeof makeSawGuide === 'function' ? makeSawGuide : undefined, solveWithInventory, solveSpaced, planContours, planIrregular,
    plan1dCuts, plan2dCuts, plan2dSawCuts, evaluateSawLayouts, solveSaw, planRoute, solveCnc,
    plan1d_cuts: plan1dCuts, plan2d_cuts: plan2dCuts,
  };
}
