// Joy Space is alive: the clock app shows the real time, the weather app shows the sky as it is,
// an app lights up under the finger, and a shooting star crosses now and then (space.js).
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_alive.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-alive-'));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_FILES: join(data, 'Files') } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const slow = Number(process.env.PINE_TEST_SLOW) || 1, big = Number(process.env.PINE_TEXT) || 1;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 384, height: 832 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => { proc.stdin.write(json + '\n'); const html = await next(); await page.evaluate(h => window.pine.render(h), html); });
await page.route(/^https:/, r => r.abort());
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
if (big > 1) await page.addStyleTag({ content: `.pm-spacepage .p-app.pm-st>span,.pm-door b{font-size:${14 * big}px!important}.pm-spacepage .pm-sub,.pm-door small,.pm-sbot .pm-blabel{font-size:${11.5 * big}px!important}` });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const wait = ms => page.waitForTimeout(ms * slow);
const send = async a => { await page.evaluate(a => window.pine.send(a), a); await wait(700); };
const shot = name => shots && page.screenshot({ path: `${shots}/${name}.png` });


const places = () => page.evaluate(async () => {
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const out = {}; document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => { const r = b.getBoundingClientRect(); out[b.dataset.key] = [Math.round(r.left), Math.round(r.top)]; }); return out;
});
const same = (a, b) => Object.keys(a).every(k => b[k] && Math.abs(a[k][0] - b[k][0]) <= 2 && Math.abs(a[k][1] - b[k][1]) <= 2);
if (big > 1) await send({ type: 'back' });
await wait(1500);

// The clock app: hands at the real time, and turning.
{ const c = await page.evaluate(() => {
    const i = document.querySelector('.pm-spacepage .p-app[data-app=clock] > i'), d = new Date();
    const turn = n => { const h = i.querySelector('.pm-chand-' + n); return h ? [parseFloat(h.style.rotate), getComputedStyle(h).animationName, parseFloat(getComputedStyle(h).animationDuration)] : null; };
    return { face: i.classList.contains('pm-clockface'), h: turn('h'), m: turn('m'), s: turn('s'), want: { h: ((d.getHours() % 12) + d.getMinutes() / 60) * 30, m: (d.getMinutes() + d.getSeconds() / 60) * 6 } };
  });
  const near = (a, b) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
  check(c.face && c.h && c.m && c.s, 'the clock app has a face with three hands');
  check(c.h && near(c.h[0], c.want.h) < 3 && near(c.m[0], c.want.m) < 12, `set to the time it is (hour hand ${c.h && c.h[0]} for ${c.want.h.toFixed(1)}, minute hand ${c.m && c.m[0]} for ${c.want.m.toFixed(1)})`);
  check(c.h && c.h[1] === 'pm-turn' && c.h[2] === 43200 && c.m[2] === 3600 && c.s[2] === 60, 'and they turn by themselves: once in 12 hours, an hour and a minute'); }

// The weather app shows the sky as it is now.
{ const icon = () => page.textContent('.pm-spacepage .p-app[data-app=weather] > i');
  for (const [weather, hour, want] of [['snow', 12, '❄️'], ['rain', 12, '🌧️'], ['clear', 12, '☀️'], ['clear', 23, '🌙']]) {
    await page.evaluate(o => window.pineSpace.debug(o), { weather, hour }); await send({ type: 'back' });
    const got = await icon(); check(got === want, `weather app in ${weather} at ${hour}:00 shows ${want} (${got})`);
  }
  await page.evaluate(() => window.pineSpace.debug({ weather: null, hour: 12 })); await send({ type: 'back' }); await wait(600); }

// Under the finger an app lights up; nothing else changes, and nothing moves.
{ const sel = '.pm-spacepage .p-app[data-app=calc]', was = await places();
  const r = await page.locator(sel + ' > i').boundingBox();
  await page.mouse.move(r.x + r.width / 2, r.y + r.height / 2); await page.mouse.down(); await page.waitForTimeout(200);
  const lit = await page.evaluate(() => [...document.querySelectorAll('.pm-press')].map(b => b.dataset.app));
  check(lit.length === 1 && lit[0] === 'calc', `the app under the finger lights up (${lit})`);
  check(same(was, await places()), 'and no app moves');
  await shot('alive-press');
  await page.mouse.move(r.x + r.width / 2 + 60, r.y + 40, { steps: 4 }); await page.mouse.up(); await wait(500);
  check(!(await page.locator('.pm-press').count()), 'letting go puts the light out'); }

// A shooting star now and then: only in a clear sky, and never for someone who asked for less motion.
{ await wait(600);
  check(await page.evaluate(() => window.pineSpace.shoot()) && await page.locator('.pm-shoot').count() === 1, 'a shooting star crosses the sky');
  await shot('alive-star'); await wait(1500);
  check(!(await page.locator('.pm-shoot').count()), 'and is gone');
  await page.evaluate(() => window.pineSpace.debug({ weather: 'rain' }));
  check(!(await page.evaluate(() => window.pineSpace.shoot())), 'none in the rain');
  await page.evaluate(() => window.pineSpace.debug({ weather: null }));
  await page.emulateMedia({ reducedMotion: 'reduce' });
  check(!(await page.evaluate(() => window.pineSpace.shoot())), 'none with reduced motion');
  check((await page.locator('.pm-spacepage .p-app[data-app=clock] .pm-chand-m').evaluate(h => getComputedStyle(h).animationName)) === 'none', 'and the clock still shows the time, without ticking'); }

await browser.close(); proc.kill();
