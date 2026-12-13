const assert = require('node:assert/strict');
const {chromium} = require(process.env.PLAYWRIGHT_PATH || 'playwright');
const {solveWorkshop,renderSawGuide} = require(process.env.CUT_PLANNING_DIST);
const {strips} = require('../saw-plan-smoke.cjs');

async function run() {
  const browser = await chromium.launch({headless:true});
  try {
    const {problem} = strips();
    problem.demands[0].name = '</span><img src=x onerror="window.bad=true">';
    const plan = solveWorkshop(problem);
    const page = await browser.newPage({viewport:{width:360,height:740}});
    const errors=[];
    page.on('pageerror',error=>errors.push(error.message));
    await page.setContent(renderSawGuide(plan,'mm'));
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
