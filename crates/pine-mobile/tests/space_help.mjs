// Joy helps inside the space: "where is Calculator?" flies the view to it and it pulses, typing to
// Joy dims every app that doesn't match, apps that fit the moment glow, and Joy can offer to bring
// the most used app up front, which happens only on a yes (space.js, spacetalk.rs).
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_help.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-help-'));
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


// Where every app stands on the screen (the tile itself: its icon bobs a few pixels on the spot).
const places = () => page.evaluate(async () => {
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const out = {}; document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => { const r = b.getBoundingClientRect(); out[b.dataset.key] = [Math.round(r.left), Math.round(r.top)]; }); return out;
});
const same = (a, b, skip) => Object.keys(a).every(k => k === skip || (b[k] && Math.abs(a[k][0] - b[k][0]) <= 3 && Math.abs(a[k][1] - b[k][1]) <= 3));
const still = async () => { let last = await page.evaluate(() => window.pineSpace.debug({}).yaw); for (let k = 0; k < 50; k++) { await page.waitForTimeout(120); const now = await page.evaluate(() => window.pineSpace.debug({}).yaw); if (Math.abs(now - last) < 0.0004) return; last = now; } };
const reset = async () => { await page.evaluate(() => window.pine.send({ type: 'back' })); await wait(900); await still(); };
const ask = async text => { await page.evaluate(t => window.pine.send({ type: 'ask', text: t, here: 0, quiet: true }), text); await wait(1500); };
if (big > 1) await send({ type: 'back' });
await page.evaluate(() => window.pineSpace.debug({ hour: 15 })); await send({ type: 'back' });
await wait(1200); await still();
const home = await places();

// "Where is Calculator?": Joy says where, the view goes there and the app pulses. Nothing moves.
{ await page.evaluate(t => window.pine.send({ type: 'ask', text: t, here: 0, quiet: true }), 'Where is the calculator?');
  // The pulse lasts a few seconds: look for it as it comes, not after a fixed wait.
  let found = []; for (let k = 0; k < 60 && !found.length; k++) { await page.waitForTimeout(100); found = await page.evaluate(() => [...document.querySelectorAll('.pm-found')].map(b => b.dataset.app)); }
  await wait(1200);
  check(found.length === 1 && found[0] === 'calc', `asked where Calculator is, it pulses (${found})`);
  const said = await page.evaluate(() => (document.querySelector('.p-toast') || {}).textContent || document.querySelector('.pm-sbot .pm-say').textContent);
  check(/Calculator/.test(said), `and Joy says where (${said.trim()})`);
  await shot('help-found');
  check(!(await page.isVisible('.p-sheet')), 'without opening the chat box');
  await wait(4000);
  check(!(await page.locator('.pm-found').count()), 'the pulse stops by itself');
  await page.mouse.click(40, 640); await page.waitForTimeout(110); await page.mouse.click(40, 640); await still(); await wait(600);
  check(same(home, await places()), 'and no app has moved');
  await ask('where is the nearest pharmacy?');
  check(!(await page.locator('.pm-found').count()), 'a question that is not about an app is left to Joy'); }
await reset();

// Typing to Joy: matching apps stay bright, the rest dim.
{ await page.click('.p-ask span'); await page.waitForSelector('.p-sheet'); await wait(500);
  await page.fill('#joy-input', 'cal'); await wait(300);
  const m = await page.evaluate(() => ({ on: document.querySelector('.pm-spacepage').classList.contains('pm-sifting'), hit: [...document.querySelectorAll('.pm-spacepage .pm-match')].map(b => b.dataset.app).sort(),
    dim: getComputedStyle(document.querySelector('.pm-spacepage .p-app[data-app=notes]')).filter, lit: getComputedStyle(document.querySelector('.pm-spacepage .p-app[data-app=calendar]')).filter }));
  check(m.on && m.hit.join() === 'calc,calendar', `typing "cal" picks out Calculator and Calendar (${m.hit})`);
  check(/brightness/.test(m.dim) && m.lit === 'none', 'the others dim, those two stay bright');
  await shot('help-sift');
  await page.fill('#joy-input', 'zzzz'); await wait(300);
  check(!(await page.evaluate(() => document.querySelector('.pm-spacepage').classList.contains('pm-sifting'))), 'words that match no app dim nothing');
  await page.fill('#joy-input', ''); await wait(200);
  check(!(await page.locator('.pm-spacepage .pm-match').count()), 'and an empty box clears it');
  await page.click('.p-close'); await page.waitForSelector('.p-sheet', { state: 'detached' }); await wait(400); }

// Apps that fit the moment glow softly: Calendar and Weather in the morning.
{ const glow = () => page.evaluate(() => [...document.querySelectorAll('.pm-spacepage .pm-moment')].map(b => b.dataset.app).sort().join());
  check((await glow()) === '', 'in the afternoon nothing glows for the moment');
  await page.evaluate(() => window.pineSpace.debug({ hour: 8 })); await send({ type: 'back' }); await wait(500);
  check((await glow()) === 'calendar,weather', `in the morning Calendar and Weather glow (${await glow()})`);
  await page.evaluate(() => window.pineSpace.debug({ hour: 15 })); await send({ type: 'back' }); await wait(800); await still(); }

// Joy offers to bring the most used app up front. It moves only on a yes, and nothing else moves.
{ check(!(await page.evaluate(() => window.pineSpace.offer())), 'with nothing opened often, Joy offers nothing');
  const before = await places();
  // The app at the back, far from the viewer.
  const key = Object.keys(before).sort((a, b) => before[a][1] - before[b][1])[0];
  const name = await page.textContent(`.pm-spacepage .p-app[data-key="${key}"] > span`);
  await page.evaluate(k => window.pineSpace.debug({ opens: { [k]: 20, 'app:calc': 3 } }), key);
  check(await page.evaluate(() => window.pineSpace.offer()), 'with one app opened most, Joy offers');
  const text = await page.textContent('.pm-offer p');
  check(text.includes(name) && /up front\?/.test(text), `it asks first: "${text}"`);
  const fits = await page.locator('.pm-offer').evaluate(c => { const r = c.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && [...c.querySelectorAll('button')].every(b => b.getBoundingClientRect().height >= 44 && b.getBoundingClientRect().right <= r.right + 1); });
  check(fits, 'the question and both answers fit on the screen');
  await shot('help-offer');
  check(same(before, await places()), 'nothing moves while it asks');
  await page.click('.pm-offer >> text=No thanks'); await wait(500);
  { const after = await places(); if (!same(before, after)) console.log(JSON.stringify(before) + '\n' + JSON.stringify(after));
    check(!(await page.locator('.pm-offer').count()) && same(before, after), 'No thanks: the question goes and nothing moves'); }
  await page.evaluate(() => window.pineSpace.offer()); await page.click('.pm-offer .pm-yes'); await wait(600); await still();
  await page.mouse.click(40, 640); await page.waitForTimeout(110); await page.mouse.click(40, 640); await still(); await wait(600);
  const after = await places();
  check(after[key][1] > before[key][1] + 60, `Yes: ${name} comes up front (${before[key]} to ${after[key]})`);
  check(same(before, after, key), 'and no other app moves');
  await shot('help-front');
  await send({ type: 'back' }); await wait(900); await still();
  const kept = await places();
  check(Math.abs(kept[key][1] - after[key][1]) <= 8 && Math.abs(kept[key][0] - after[key][0]) <= 8, 'its new place is saved');
  check(!(await page.evaluate(() => window.pineSpace.offer())), 'once it is up front, Joy does not ask again'); }

await browser.close(); proc.kill();
