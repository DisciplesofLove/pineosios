// Drives Page Layout (DesignCraft flyers and posters on the phone). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/layout.mjs <path to webview_host> [screenshot dir]
import { spawn, execFileSync } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, copyFileSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
const { chromium } = createRequire(import.meta.url)('playwright');

// Test files made with designcraft-cli 0.20.1 (crates/pine-apps/testdata).
const here = process.env.PINE_TESTDATA || join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'pine-apps', 'testdata');
const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
const dl = join(data, 'Files', 'Downloads');
mkdirSync(dl, { recursive: true });
copyFileSync(join(here, 'two-pages.designcraft'), join(dl, 'Pine story.designcraft'));
copyFileSync(join(here, 'sample.designcraft'), join(dl, 'Flyer.designcraft'));
// The story's text inside the file on disk (document.json in the zip).
const story = (file, id) => JSON.parse(execFileSync('unzip', ['-p', file, 'document.json']).toString()).stories[id].text;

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

await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.fill('#pm-appsearch', 'flyer'); await settle();
check(await page.isVisible('.pm-sapp[data-app=layout]'), 'All apps: searching "flyer" finds Page Layout');
await page.click('.pm-sapp[data-app=layout]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.a-file:has-text("Pine story")') && await page.isVisible('.a-file:has-text("Flyer")') && !(await page.isVisible('[data-pick]')), 'layouts listed; no picker button without a file picker');

await page.click('.a-file:has-text("Pine story")');
await page.waitForSelector('.ly-page');
check(await page.locator('.ly-page').count() === 2 && (await page.textContent('.w-head small')).startsWith('2 pages'), 'both pages are shown');
const [pw, ph] = await page.locator('.ly-page').first().evaluate(p => [p.offsetWidth, p.offsetHeight]);
check(Math.abs(ph / pw - 792 / 612) < 0.01, 'a page keeps its shape');
check(await page.locator('.ly-page').first().locator('path[fill="#2e7d32"]').count() === 1, 'the green box is drawn in its color');
const bold = await page.locator('.ly-page').first().locator('span:text-is("small bird")').evaluate(s => [getComputedStyle(s).fontWeight, s.getBoundingClientRect().height]);
const plain = await page.locator('.ly-page').first().locator('.ly-p').first().locator('span').first().evaluate(s => s.getBoundingClientRect().height);
check(bold[0] === '700' && bold[1] > plain * 1.3, 'the lead paragraph is bigger, with its bold words');
// Page 2 goes on with the story where page 1's frame is full.
const flow = await page.locator('.ly-page').nth(1).locator('.ly-text').evaluate(t => { const r = t.getBoundingClientRect(); const words = [...t.querySelectorAll('span')]; const first = words.find(s => s.getBoundingClientRect().bottom > r.top + 2); return first ? first.textContent : ''; });
check(flow.length > 0 && !flow.startsWith('The pine tree'), `page 2 carries on the text (${flow.slice(0, 30)}…)`);
await shot('layout-open');

await page.locator('.ly-page').first().locator('.ly-text').click(); await settle();
check(await page.isVisible('#layout-text') && (await page.inputValue('#layout-text')).startsWith('The pine tree on the hill'), 'tapping text opens it to change');
check(await page.evaluate(() => document.activeElement && document.activeElement.id === 'layout-text'), 'the keyboard comes up');
const before = await page.inputValue('#layout-text');
await page.fill('#layout-text', before.replace('woke up early every morning', 'woke up late'));
await page.click('.w-edit button:text-is("Done")'); await settle();
const file = join(dl, 'Pine story.designcraft');
check(story(file, '11') === before.replace('woke up early every morning', 'woke up late'), 'saved into the file at once');
check(await page.locator('.ly-page').first().locator('span:text-is("small bird")').count() === 1, 'the bold words stay bold where they still fit');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check(await page.locator('.ly-page').first().locator('.ly-p').first().textContent() === 'The pine tree on the hill woke up late to watch the sun.', 'the page shows the new words');
await page.click('[aria-label="Undo"]'); await settle();
check(story(file, '11').startsWith('The pine tree on the hill woke up early every morning'), 'undo puts the words back, in the file too');
const zip = execFileSync('unzip', ['-Z1', file]).toString().trim().split('\n');
check(zip[0] === 'mimetype' && zip.includes('preview.png'), 'the file keeps its parts, mimetype first');

await page.fill('#layout-ask', 'make the title red');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'layout.ask').pop();
check(asked && asked.args.text === 'make the title red', 'Ask Joy sends the request');

await page.evaluate(() => window.pine.send({ type: 'back' })); await settle();
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'layout.back', args: {} })); await settle();
await page.evaluate(() => window.pine.send({ type: 'open', app: 'layout' })); await page.waitForSelector('.a-file:has-text("Flyer")');
await page.click('.a-file:has-text("Flyer")');
await page.waitForFunction(() => { const i = document.querySelector('.ly-pic img'); return i && i.complete && i.naturalWidth === 240; }, null, { timeout: 10000 });
check(true, 'a placed picture is shown');
check(await page.locator('path[fill="#f59e0b"]').count() === 1, 'the orange circle is drawn');
await shot('layout-flyer');

await browser.close();
proc.kill();
