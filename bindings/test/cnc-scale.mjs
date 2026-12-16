// Opt-in release workloads, run against the staged native and WASM packages.
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { checkCapacity } from './cnc-workloads.mjs';

const require = createRequire(import.meta.url);
const dist = process.env.CUT_PLANNING_DIST;
for (const entry of ['node','wasm/nodejs.cjs']) {
  const {startCnc} = require(join(dist,entry));
  const metrics = checkCapacity(startCnc,true,() => {
    const {heapUsed,rss,external} = process.memoryUsage();
    return {heapUsed,rss,external};
  });
  console.log(entry, metrics);
}

// Exercise serialization and parsing at the WASM default collection limit.
// The next copy still fits its sheet and must trigger the output budget.
const {solveCnc} = require(join(dist,'wasm/nodejs.cjs'));
const machine = {tools:[{feed_per_minute:60,clearance:0}], rapid_per_minute:60,
  change_seconds:0, engage_seconds:1};
const template = Array.from({length:100},(_,i)=>({
  tool:0,start:[0,0],end:[0,0],distance:0,after:i ? [i-1] : [],
}));
const collect = quantity => solveCnc({
  sheets:[{name:'sheet',width:50,height:50,quantity:5}],
  demands:[{name:'panel',width:1,height:1,can_rotate:false,quantity}],
},machine,[template],{},{max_solves:1});
assert.throws(()=>collect(10_001),/output exceeds collector budget/);
const {sheets} = collect(10_000);
assert.equal(sheets.length,4);
assert(sheets.every(s=>s.operations.length===250_000 && s.route.order.length===250_000));
console.log('WASM collected 1,000,000 operations and refused 1,000,100',process.memoryUsage());
