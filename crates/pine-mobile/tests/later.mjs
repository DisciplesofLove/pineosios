// Asked while the PC is off: Joy saves it, it shows on the rundown, and "Don't do it" takes it off.
//   node crates/pine-mobile/tests/later.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { writeFileSync, mkdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
// The away-from-home link with nobody behind it: the PC is off.
const gateway = createServer((_, res) => { res.writeHead(502); res.end('bad gateway'); });
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
rmSync(join(dir, 'data', 'joy-later.json'), { force: true });
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url: `http://127.0.0.1:${gateway.address().port}/v1`, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_TEST_KEEP_JOY: '1' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
const send = async json => {
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
};
await page.exposeFunction('pineHost', send);
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(400 * slow);
const act = a => page.evaluate(j => window.pineHost(j), JSON.stringify(a));

await act({ type: 'ask', text: 'Write a thank-you email to the flower supplier' });
await page.waitForSelector('text=so I saved that', { timeout: 15000 * slow });
check(true, 'Joy says it is saved, not that she can\'t');
if (shots) await page.screenshot({ path: `${shots}/later-chat.png` });
await act({ type: 'ask', text: 'Ask ATOM to make a flyer for the Saturday market' });
await act({ type: 'back' }); await settle();
await page.click('.pm-stab[data-tab=today]'); await settle();
const cards = page.locator('.pm-today .pm-tcard', { has: page.locator('text=Don\'t do it') });
check(await page.isVisible('.pm-today h4 >> text=Saved for when your PC is back') && await cards.count() === 2, 'both wait on the rundown');
if (shots) await page.screenshot({ path: `${shots}/later-rundown.png` });
await cards.filter({ hasText: 'flyer' }).locator('text=Don\'t do it').click(); await settle();
check(await cards.count() === 1 && await cards.filter({ hasText: 'thank-you email' }).count() === 1, 'Don\'t do it takes off just that one');

rmSync(join(dir, 'data', 'joy-later.json'), { force: true });
rmSync(join(dir, 'joy.json'), { force: true });
gateway.close();
gateway.closeAllConnections();
await browser.close();
proc.kill();
