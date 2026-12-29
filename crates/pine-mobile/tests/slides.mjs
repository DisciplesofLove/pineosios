// Drives Slides (PowerPoint decks on the phone). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/slides.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, existsSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
mkdirSync(join(data, 'Files', 'Documents'), { recursive: true });
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_FILES: join(data, 'Files') } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  sent.push(JSON.parse(json));
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
});
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
// Slower machines (GitHub's runners) set PINE_TEST_SLOW, e.g. 3, to give each step longer.
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(200 * slow);
const call = (method, args) => page.evaluate(([m, a]) => window.pine.send({ type: 'app_call', method: m, args: a }), [method, args]);
const titles = () => page.$$eval('.sl-wrap', ws => ws.map(w => { const b = [...w.querySelectorAll('.sl-box')].find(x => x.textContent.trim()); return b ? b.textContent.trim() : ''; }));
const deck = join(data, 'Files', 'Documents', 'Trip to Lisbon.pptx');

check(await page.locator('.p-app[data-app=slides]').count() === 0, 'home grid is left as it was');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.fill('#pm-appsearch', 'powerpoint'); await settle();
check(await page.isVisible('.pm-sapp[data-app=slides]') && !(await page.isVisible('.pm-sapp[data-app=writer]')), 'All apps: searching "powerpoint" finds Slides');
await page.click('.pm-sapp[data-app=slides]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('text=No slide decks yet') && !(await page.isVisible('[data-pick]')), 'empty list, no picker button without a file picker');

// A deck as Joy makes it, from an outline.
await call('slides.new', { title: 'Trip to Lisbon', outline: '# Trip to Lisbon\nMarch 2027\n# Plan\n- Flights\n- Hotel\n\t- near the river\n# Budget\n- 1200 euros' });
await page.evaluate(() => window.pine.send({ type: 'open', app: 'slides' })); await page.waitForSelector('.sl-slide');
check(existsSync(deck), 'saved as .pptx in Documents');
check((await page.locator('.sl-slide').count()) === 3, 'every slide is drawn');
check(JSON.stringify(await titles()) === JSON.stringify(['Trip to Lisbon', 'Plan', 'Budget']), 'titles in order');
const [tSize, bSize] = await page.evaluate(() => {
  const ps = [...document.querySelectorAll('.sl-wrap')[1].querySelectorAll('.sl-p')];
  return [parseFloat(getComputedStyle(ps[0]).fontSize), parseFloat(getComputedStyle(ps[1]).fontSize)];
});
check(tSize > bSize && bSize > 8 && tSize < 40, `title bigger than points, sized to the slide (${tSize.toFixed(1)} / ${bSize.toFixed(1)} px)`);
check(await page.locator('.sl-wrap').nth(1).locator('.sl-bu').count() === 3, 'bullets');
// Measured in one go: a background refresh can redraw the page between two steps.
const ratio = await page.evaluate(() => { const r = document.querySelector('.sl-slide').getBoundingClientRect(); return r.height / r.width; });
check(Math.abs(ratio - 0.5625) < 0.01, '16:9 slides');
await shot('slides-deck');

// Change the points on slide 2.
await page.locator('.sl-wrap').nth(1).locator('button.sl-box:has-text("Flights")').click();
await page.waitForSelector('#slides-text');
check((await page.inputValue('#slides-text')) === 'Flights\nHotel\n- near the river', 'tapping a box opens its text');
const [ed, sl] = await Promise.all([page.locator('.w-edit').boundingBox(), page.locator('.sl-wrap').nth(1).locator('.sl-slide').boundingBox()]);
check(ed.y < sl.y, 'the editor sits above its slide, clear of the keyboard');
check(!(await page.isVisible('[aria-label="Undo"]')) && await page.locator('.sl-head').evaluate(h => getComputedStyle(h).position) !== 'sticky', 'while editing: no Undo, and the header can\'t cover Done');
const before = statSync(deck).mtimeMs;
await page.fill('#slides-text', 'Flights & trains\nHotel\n- by the river\nTickets');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check((await page.inputValue('#slides-text')).startsWith('Flights & trains'), 'typing survives a refresh');
await page.click('.w-edit button:text-is("Done")'); await settle();
const body = await page.locator('.sl-wrap').nth(1).textContent();
check(body.includes('Flights & trains') && body.includes('by the river') && body.includes('Tickets'), 'the slide shows the new text');
check(statSync(deck).mtimeMs > before, 'saved at once');
await shot('slides-edited');

// Move, add, delete, undo.
await page.locator('.sl-wrap').nth(2).locator('[aria-label="Move slide up"]').click(); await settle();
check(JSON.stringify(await titles()) === JSON.stringify(['Trip to Lisbon', 'Budget', 'Plan']), 'move a slide up');
await page.locator('.sl-wrap').nth(0).locator('[aria-label="New slide after this one"]').click();
// A busy machine can take longer than one settle to answer: wait for the box itself.
await page.waitForSelector('#slides-text', { timeout: 10000 }).catch(() => {}); await settle();
check((await page.locator('.sl-slide').count()) === 4 && await page.isVisible('#slides-text'), 'a new slide opens with its title ready to type');
check(await page.evaluate(() => document.activeElement && document.activeElement.id === 'slides-text'), 'the keyboard comes up for it');
await page.fill('#slides-text', 'Why Lisbon'); await page.click('.w-edit button:text-is("Done")'); await settle();
check(JSON.stringify(await titles()) === JSON.stringify(['Trip to Lisbon', 'Why Lisbon', 'Budget', 'Plan']), 'new slide in place, with its title');
check(await page.locator('.sl-wrap').nth(1).locator('.sl-hint').count() === 1, 'its empty text box says what to tap');
const del = page.locator('.sl-wrap').nth(2).locator('[aria-label="Delete slide"]');
await del.click(); await settle();
const armed = await page.locator('.sl-wrap').nth(2).locator('button.armed').evaluate(b => b.scrollWidth <= b.clientWidth + 1);
check(armed, '"Tap again to delete" fits its button');
check((await page.locator('.sl-slide').count()) === 4, 'delete asks first');
await page.locator('.sl-wrap').nth(2).locator('[aria-label="Delete slide"]').click(); await settle();
check(JSON.stringify(await titles()) === JSON.stringify(['Trip to Lisbon', 'Why Lisbon', 'Plan']), 'slide deleted');
await page.evaluate(() => document.querySelector('.p-page-body').scrollTop = 900); await settle();
const hb = await page.locator('.sl-head').boundingBox(), pb = await page.locator('.p-page-body').boundingBox();
check(Math.abs(hb.y - pb.y) < 6, 'Undo stays at the top while scrolling');
await page.click('[aria-label="Undo"]'); await settle();
check((await page.locator('.sl-slide').count()) === 4, 'undo brings it back');

await page.fill('#slides-ask', 'add a slide about food');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'slides.ask').pop();
check(asked && asked.args.text === 'add a slide about food' && await page.isVisible('text=add a slide about food'), 'Ask Joy sends the request');

await browser.close();
proc.kill();
