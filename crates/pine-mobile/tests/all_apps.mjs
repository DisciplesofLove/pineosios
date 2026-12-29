// The All apps list under a real finger (touches sent through Chromium's input pipeline):
// it scrolls, and it stays where it was when the screen behind it is drawn again.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/all_apps.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-allapps-'));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: data } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
// A phone has far more apps than the four samples: 60 more go in the list. And something on
// the screen behind it (a clock, a battery) changes with every draw, as on a real phone.
let n = 0;
const phone = html => {
  const more = Array.from({ length: 60 }, (_, i) => `<button class="pm-aapp" data-pkg="t.app${i}" data-name="test ${i}"><i>T</i><span>Test ${i}</span></button>`).join('');
  return html.replace('<p class="pm-dtip">', more + '<p class="pm-dtip">') + `<i hidden data-draw="${++n}"></i>`;
};
await page.exposeFunction('pineHost', async json => {
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html.charCodeAt(0) === 1 ? html : phone(html));
});
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const wait = ms => page.waitForTimeout(ms * slow);
const top = () => page.evaluate(() => { const g = document.querySelector('.pm-dgrid'); return g ? Math.round(g.scrollTop) : -1; });
const refresh = async () => { const was = n; await page.evaluate(() => window.pine.send({ type: 'refresh' })); for (let i = 0; i < 50 && n === was; i++) await wait(50); await wait(100); };
const cdp = await page.context().newCDPSession(page);
const swipe = async (from, to, hold) => {
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: 195, y: from }] });
  for (let i = 1; i <= 12; i++) { await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: 195, y: from + (to - from) * i / 12 }] }); await page.waitForTimeout(16); }
  if (hold) await wait(hold);
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
};

await page.click('.pm-all'); await page.waitForSelector('.pm-drawer'); await wait(300);
check(await page.evaluate(() => { const g = document.querySelector('.pm-dgrid'); return g.scrollHeight > g.clientHeight + 200; }), 'there are more apps than fit');
await swipe(650, 250, 200); await wait(700);
const at = await top();
check(at > 200, `a swipe up scrolls the list (${at})`);
await refresh();
check(Math.abs(await top() - at) < 3, `it stays there when the screen is drawn again (${await top()})`);
if (shots) await page.screenshot({ path: `${shots}/all-apps-scrolled.png` });
await wait(6500);
check(Math.abs(await top() - at) < 3, `and after the phone's own refreshes (${await top()})`);

// A flick keeps rolling while the screen is redrawn, and never jumps back.
const before = await top();
await swipe(650, 350); await wait(100); await refresh(); await wait(800);
check(await top() > before + 90, `a flick goes on down the list (${before} -> ${await top()})`);

// The menu of an app far down opens without losing the place, and closes back to it.
const deep = await top();
await page.evaluate(() => window.pine.send({ type: 'app_menu', package: 'sample.maps' })); await wait(400);
check(Math.abs(await top() - deep) < 3, 'an app\'s menu keeps the list where it was');
await page.evaluate(() => window.pine.back()); await wait(400);
check(Math.abs(await top() - deep) < 3, 'so does closing that menu');

// A new search starts at its first match; opened afresh, the list starts at the top.
await page.fill('#pm-appsearch', 'test'); await wait(200);
check(await top() === 0, 'a search shows its first match');
await page.click('.pm-dclose'); await wait(400);
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer'); await wait(300);
check(await top() === 0, 'opened again, it starts at the top');

await browser.close(); proc.kill();
