const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {chromium} = require(process.env.PLAYWRIGHT_PATH || 'playwright');
const {solveWorkshop,renderSawGuide} = require(process.env.CUT_PLANNING_DIST + '/node');
const {strips} = require('../saw-plan-smoke.cjs');

async function run() {
  const browser = await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH});
  try {
    const {problem} = strips();
    problem.demands[0].name = '</span><img src=x onerror="window.bad=true">';
    const plan = solveWorkshop(problem);
    const page = await browser.newPage({viewport:{width:360,height:740}});
    const errors=[];
    page.on('pageerror',error=>errors.push(error.message));
    const dir = join(process.env.CUT_PLANNING_DIST, 'wasm');
    const pkg = require(join(dir, 'package.json'));
    const example = readFileSync(join(dir, 'README.md'), 'utf8').match(/```js\r?\n([\s\S]*?)\r?\n```/);
    assert(example, 'Missing browser README example');
    const imports = {[pkg.name + '/two-d/web']: pkg.exports['./two-d/web'].default};
    // Load the web module exactly as Cutter does, including WASM fetched by a worker.
    await page.route('https://planner.test/**', route => {
      const path = new URL(route.request().url()).pathname;
      if (path === '/') return route.fulfill({contentType:'text/html',
        body:`<!doctype html><script type="importmap">${JSON.stringify({imports})}</script>`});
      if (path === '/example.mjs') return route.fulfill({contentType:'text/javascript', body:example[1]});
      if (path === '/cnc-workloads.mjs') return route.fulfill({
        contentType:'text/javascript',path:join(__dirname,'cnc-workloads.mjs')
      });
      if (path === '/worker.js') return route.fulfill({
        contentType:'text/javascript',
        body: `import init, {solveWorkshop,renderSawGuide,startCnc} from '/two-d/web.mjs';
          import {checkCapacity} from '/cnc-workloads.mjs';
          const {memory} = await init();
          const job = solveWorkshop(${JSON.stringify(problem)});
          const metrics = checkCapacity(startCnc,${process.env.CNC_SCALE === '1'},
            () => ({wasmMemory:memory.buffer.byteLength}));
          postMessage({guide:renderSawGuide(job, 'mm'),metrics});`
      });
      if (!['/two-d/web.mjs','/two-d/web/planner.js','/two-d/web/planner_bg.wasm'].includes(path)) {
        return route.abort();
      }
      return route.fulfill({path:join(process.env.CUT_PLANNING_DIST,'wasm',path),
        contentType:path.endsWith('.wasm') ? 'application/wasm' : 'text/javascript'});
    });
    await page.goto('https://planner.test/');
    const messages = [];
    page.on('console', message => messages.push(message.text()));
    await page.evaluate(async () => { await import('/example.mjs'); });
    assert(messages.includes('3'), 'The browser README example should produce three passes');
    const {guide,metrics} = await page.evaluate(timeout => new Promise((resolve,reject) => {
      const worker = new Worker('/worker.js',{type:'module'});
      const timer = setTimeout(() => reject(new Error('Worker did not return a guide')),timeout);
      worker.onerror = error => reject(new Error(error.message));
      worker.onmessage = event => {
        clearTimeout(timer);
        worker.terminate();
        resolve(event.data);
      };
    }), process.env.CNC_SCALE === '1' ? 300000 : 15000);
    assert.equal(metrics[0].operations,600);
    if (process.env.CNC_SCALE === '1') console.log('browser worker',metrics);
    assert.equal(guide,renderSawGuide(plan,'mm'));
    await page.setContent(guide);
    const active = page.locator('article:visible');
    assert.equal(await active.count(),1);
    assert.match(await active.innerText(),/Take S1/);
    await page.getByText('Next pass').click();
    assert.match(await active.innerText(),/Pass 2 of 3/);
    await page.keyboard.press('ArrowRight');
    assert.equal(await page.locator('#next').isDisabled(),true);
    await page.getByText('Back').click();
    assert.match(await active.innerText(),/Pass 2 of 3/);
    assert.equal(await page.locator('img').count(),0);
    await page.emulateMedia({media:'print'});
    assert.equal(await active.count(),3);
    await page.emulateMedia({media:'screen'});
    await page.getByText('Show all').click();
    assert.equal(await active.count(),3);
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth));
    assert.deepEqual(errors,[]);
  } finally {await browser.close();}
}
run().catch(e=>{console.error(e);process.exitCode=1;});
