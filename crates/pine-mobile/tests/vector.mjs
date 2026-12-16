// Drives Vector (SVG drawings on the phone). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/vector.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const LOGO = `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100" viewBox="0 0 200 100">
  <rect width="200" height="100" fill="#ffffff"/>
  <circle id="dot" cx="50" cy="50" r="30" fill="#e53935" onclick="window.hacked = 1"/>
  <script>window.hacked = 2</script>
  <a xlink:href="javascript:window.hacked = 3"><text x="110" y="60" font-size="20">Joy</text></a>
</svg>`;

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
const dl = join(data, 'Files', 'Downloads');
mkdirSync(dl, { recursive: true });
writeFileSync(join(dl, 'Logo.svg'), LOGO);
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
const settle = () => page.waitForTimeout(250 * slow);
// A point in the drawing's units, on the screen.
const at = (x, y) => page.evaluate(([x, y]) => {
  const s = document.querySelector('.vx-stage svg'), p = s.createSVGPoint(); p.x = x; p.y = y;
  const q = p.matrixTransform(s.getScreenCTM()); return [q.x, q.y];
}, [x, y]);
const drag = async (a, b) => { await page.mouse.move(...a); await page.mouse.down(); await page.mouse.move(...b, { steps: 6 }); await page.mouse.up(); await settle(); };
const tap = async a => { await page.mouse.move(...a); await page.mouse.down(); await page.mouse.up(); await settle(); };
const count = sel => page.locator('.vx-stage svg').evaluate((s, sel) => s.querySelectorAll(sel).length, sel);

await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.fill('#pm-appsearch', 'svg'); await settle();
check(await page.isVisible('.pm-sapp[data-app=vector]'), 'All apps: searching "svg" finds Vector');
await page.click('.pm-sapp[data-app=vector]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.a-file:has-text("Logo.svg")') && !(await page.isVisible('[data-pick]')), 'drawings listed; no picker button without a file picker');

await page.click('.a-file:has-text("Logo.svg")');
await page.waitForSelector('.vx-stage svg circle', { timeout: 10000 });
check(await count('script') === 0 && !(await page.locator('#dot').getAttribute('onclick')) && await count('a[*|href]') === 0, 'scripts, handlers and javascript links are taken out');
await page.waitForTimeout(200);
check(await page.evaluate(() => window.hacked) === undefined, 'nothing in the drawing ran');
const st = await page.locator('.vx-stage').boundingBox();
check(st.height > 150 && st.width > 300, 'the drawing fills the width');
await shot('vector-open');

await tap(await at(50, 50));
check(await page.locator('.vx-ui rect').getAttribute('visibility') === 'visible' && await page.locator('[aria-label="Delete the selected shape"]').isEnabled(), 'tapping the circle selects it');
await page.click('[aria-label="Color #1e88e5"]'); await settle();
check(await page.locator('#dot').evaluate(c => getComputedStyle(c).fill) === 'rgb(30, 136, 229)', 'a swatch colors it');
await drag(await at(50, 50), await at(90, 60));
const tr = await page.locator('#dot').getAttribute('transform');
check(/^translate\((39|40|41)(\.\d+)? (9|10|11)(\.\d+)?\)$/.test(tr || ''), `dragging moves it with the finger (${tr})`);
await tap(await at(5, 95));
check(await page.locator('.vx-ui rect').getAttribute('visibility') === 'hidden', 'the page under it is not picked up');

await page.evaluate(() => { window.firstSvg = document.querySelector('.vx-stage svg'); });
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check(await page.evaluate(() => document.querySelector('.vx-stage svg') === window.firstSvg), 'edits survive a redraw');

await page.click('button:text-is("Undo")'); await settle();
check(!(await page.locator('#dot').getAttribute('transform')) && await page.locator('#dot').evaluate(c => getComputedStyle(c).fill) === 'rgb(30, 136, 229)', 'undo takes back the move only');

const rects = await count('rect');
await page.click('[aria-label="Draw a box"]');
await drag(await at(120, 10), await at(180, 40));
check(await count('rect') === rects + 1 && await page.locator('[aria-label="Select and move"]').evaluate(b => b.classList.contains('on')), 'a box is drawn, then back to moving');

await page.click('[aria-label="Add text"]');
await tap(await at(20, 90));
check(await page.isVisible('#vx-text') && await page.evaluate(() => document.activeElement && document.activeElement.id === 'vx-text'), 'new text: the text box comes up');
await page.fill('#vx-text', 'Hello'); await settle();
check(await page.locator('.vx-stage svg').evaluate(s => [...s.querySelectorAll('text')].some(t => t.textContent === 'Hello')), 'typing changes the text');
await page.click('[aria-label="Bigger text"]'); await settle();

await page.click('[aria-label="Draw freehand"]');
const paths = await count('path');
await drag(await at(100, 80), await at(150, 95));
check(await count('path') === paths + 1, 'freehand draws a line');
await page.click('[aria-label="Delete the selected shape"]'); await settle();
check(await count('path') === paths, 'delete takes it out');
await shot('vector-edit');

await page.click('button:text-is("Save a copy")');
await page.waitForFunction(() => document.querySelector('.w-head b') && document.querySelector('.w-head b').textContent === 'Logo edited.svg', null, { timeout: 10000 });
const copy = join(dl, 'Logo edited.svg');
const saved = existsSync(copy) ? readFileSync(copy, 'utf8') : '';
check(saved.includes('Hello') && saved.includes('rgb(30, 136, 229)') && !saved.includes('vx-ui') && !saved.includes('<script'), 'saved as a new copy with the changes');
check(readFileSync(join(dl, 'Logo.svg'), 'utf8') === LOGO, 'the original is kept');
await page.waitForSelector('.vx-stage svg circle', { timeout: 10000 });
await tap(await at(50, 50));
await page.click('[aria-label="Color #43a047"]'); await settle();
await page.click('button:text-is("Replace this drawing")'); await settle();
check(readFileSync(copy, 'utf8') === saved && await page.isVisible('button:text-is("Tap again to replace Logo edited.svg")'), 'replace asks first, naming the file');
await page.click('button:text-is("Tap again to replace Logo edited.svg")');
await page.waitForFunction(() => document.querySelector('.w-head small') && document.querySelector('.w-head small').textContent.includes('Saved as Logo edited.svg'), null, { timeout: 10000 });
check(readFileSync(copy, 'utf8').includes('rgb(67, 160, 71)') && !existsSync(join(dl, 'Logo edited 2.svg')), 'replace writes over the open drawing');

await page.fill('#vector-ask', 'make it a badge');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'vector.ask').pop();
check(asked && asked.args.text === 'make it a badge', 'Ask Joy sends the request');

await page.evaluate(() => window.pine.send({ type: 'back' })); await settle();
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'vector.back', args: {} })); await settle();
await page.evaluate(() => window.pine.send({ type: 'open', app: 'vector' })); await page.waitForSelector('.a-file:has-text("Logo.svg")');
await page.click('[aria-label="New drawing"]');
await page.waitForSelector('.vx-stage svg', { timeout: 10000 });
check((await page.textContent('.w-head b')) === 'Drawing.svg' && existsSync(join(data, 'Files', 'Documents', 'Drawing.svg')), 'New drawing makes a blank page in Documents');

await browser.close();
proc.kill();
