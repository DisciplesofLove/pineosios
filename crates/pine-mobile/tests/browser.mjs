// Joy's Browser screen: pages still open, search site, and Joy's browser or the phone's own.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/browser.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: mkdtempSync(join(tmpdir(), 'pine-browser-')), PINEOS_CHAT_NET: 'off' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const first = await next();
// The Android browser (BrowserActivity.kt) says which pages it has open.
const bus = async (bus, params) => { proc.stdin.write(JSON.stringify({ bus, params }) + '\n'); return (await next()).result; };
await bus('browser.keep_tabs', { tabs: [{ title: 'Weather today', url: 'https://weather.example/today' }, { title: '', url: 'https://news.example/today' }] });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
const sent = [];
await page.exposeFunction('pineHost', async json => {
  const a = JSON.parse(json);
  // Not really opened: this machine has no phone browser.
  if (a.method === 'browser.open') { sent.push(a.args.url); return page.evaluate(() => window.pine.render(document.querySelector('#pine-root').innerHTML)); }
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
});
await page.setContent(first);
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const settle = () => page.waitForTimeout(250 * (Number(process.env.PINE_TEST_SLOW) || 1));

await page.evaluate(() => window.pine.send({ type: 'open', app: 'browser' })); await page.waitForSelector('.br-tab'); await settle();
check((await page.locator('.br-tab b').allTextContents()).join() === 'Weather today,news.example', 'pages still open are listed by name');
check(await page.isVisible('.a-tile:has-text("YouTube")'), 'everyday bookmarks');
if (shots) await page.screenshot({ path: `${shots}/browser.png` });
await page.click('.br-tab >> nth=0'); await settle();
check(sent.join() === 'https://weather.example/today', 'a tap goes back to it');
check(await page.locator('.br-opts .on').allTextContents().then(t => t.join()) === "Joy's browser,Google", 'Joy\'s browser and Google to start with');
await page.click('.br-opts button:has-text("My phone\'s browser")'); await settle();
await page.click('.br-opts button:has-text("DuckDuckGo")'); await settle();
check(await page.locator('.br-opts .on').allTextContents().then(t => t.join()) === "My phone's browser,DuckDuckGo", 'both can be changed');
check((await bus('browser.resolve', { text: 'cats' })).url === 'https://duckduckgo.com/?q=cats', 'and searches follow');
check(await page.evaluate(() => { const b = document.querySelector('.p-page-body'); return b.scrollWidth <= b.clientWidth; }), 'it fits the screen');
await browser.close(); proc.kill();
