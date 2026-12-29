// Smooth on every phone (space.js): the space rests when nobody touches it, a phone that draws
// slowly gets the plain look by itself, and Calm mode (or the phone's reduce-motion setting) turns
// the ambient motion off. None of it moves an app.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_smooth.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-smooth-'));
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
const same = (a, b) => Object.keys(a).every(k => b[k] && Math.abs(a[k][0] - b[k][0]) <= 3 && Math.abs(a[k][1] - b[k][1]) <= 3);
const dbg = o => page.evaluate(o => window.pineSpace.debug(o), o || {});
const has = c => page.evaluate(c => document.querySelector('.pm-spacepage').classList.contains(c), c);
// What the ambient motion is doing: a tile's icon and the character.
const motion = () => page.evaluate(() => { const i = getComputedStyle(document.querySelector('.pm-spacepage .p-app[data-app=notes] > i')), b = getComputedStyle(document.querySelector('.pm-sbot svg')); return { icon: i.animationName, iconState: i.animationPlayState, bot: b.animationName, botState: b.animationPlayState }; });
// The icon's own offset inside its tile, to see whether it is still bobbing.
const bob = () => page.evaluate(() => { const b = document.querySelector('.pm-spacepage .p-app[data-app=notes]'), i = b.querySelector('i'); return i.getBoundingClientRect().top - b.getBoundingClientRect().top; });
const moves = async () => { const seen = []; for (let k = 0; k < 8; k++) { seen.push(await bob()); await page.waitForTimeout(160); } return Math.max(...seen) - Math.min(...seen); };
if (big > 1) await send({ type: 'back' });
await wait(1500);
await dbg({ hour: 15, idle: 0, calm: false }); await wait(300);
const home = await places();

// To begin with: awake, not calm, the full look, and things gently move.
{ const d = await dbg(), m = await motion();
  check(!d.rest && !d.calm && !d.lite, 'to begin with the space is awake, with the full look');
  check(m.icon !== 'none' && m.iconState === 'running' && (await moves()) > 0.3, 'and the icons gently float'); }

// Rest: untouched for a while, the ambient motion pauses. A touch wakes it at once.
{ await dbg({ idle: 60000 }); await wait(300);
  const m = await motion();
  check(await has('pm-rest') && m.iconState === 'paused' && m.botState === 'paused', 'left alone, the space rests: the floating pauses');
  check((await moves()) < 0.2, 'and nothing drifts while it rests');
  check(same(home, await places()), 'no app moves when it goes to rest');
  check(!(await page.evaluate(() => window.pineSpace.shoot())), 'no shooting stars while it rests');
  const clock = await page.evaluate(() => getComputedStyle(document.querySelector('.pm-spacepage .pm-chand-s')).animationPlayState);
  check(clock === 'running', 'the clock keeps the time all the same');
  await shot('smooth-rest');
  await page.mouse.move(60, 300); await page.mouse.move(64, 304); await wait(200);
  const w = await motion();
  check(!(await has('pm-rest')) && w.iconState === 'running', 'a touch wakes it at once');
  check(same(home, await places()), 'and no app moved'); }

// It doesn't go to rest while Joy is listening.
{ await page.evaluate(() => document.querySelector('.pm-spacepage').classList.add('pm-space-listening'));
  await dbg({ idle: 60000 }); await wait(200);
  check(!(await has('pm-rest')), 'it stays awake while Joy is listening');
  await page.evaluate(() => document.querySelector('.pm-spacepage').classList.remove('pm-space-listening'));
  await dbg({ idle: 0 }); }

// Lite: a phone that keeps drawing slowly gets the plain look; a few slow frames don't count.
{ await dbg({ pace: Array(90).fill(16).map((v, k) => k % 10 ? v : 45) });
  check(!(await dbg()).lite && !(await has('pm-lite')), 'a few slow frames change nothing');
  await dbg({ pace: Array(90).fill(42) }); await wait(200);
  const m = await motion();
  check((await dbg()).lite && await has('pm-lite'), 'drawing slowly for a while turns on the plain look');
  check(m.icon === 'none', 'the plain look drops the floating');
  const name = await page.evaluate(() => { const s = document.querySelector('.pm-spacepage .p-app[data-app=notes] > span'), c = getComputedStyle(s); return { size: parseFloat(c.fontSize), seen: c.visibility !== 'hidden' && s.textContent.length > 0 }; });
  check(name.seen && name.size >= 14, `names stay as big and readable (${name.size} px)`);
  check(same(home, await places()), 'no app moves for the plain look');
  await shot('smooth-lite');
  await send({ type: 'back' }); await wait(500);
  check(await has('pm-lite'), 'it stays after a redraw');
  await dbg({ lite: false }); await wait(200);
  check(!(await has('pm-lite')), 'and it can be lifted again'); }

// Calm mode: the switch in the studio turns the ambient motion off, and it stays off.
{ const r = await page.locator('.pm-sbot svg').boundingBox(); await page.mouse.move(r.x + r.width / 2, r.y + r.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await page.waitForSelector('.pm-studio'); await wait(300);
  const sw = page.locator('#pm-stcalm'); await sw.scrollIntoViewIfNeeded();
  check(await sw.isVisible() && !(await sw.isChecked()), 'the studio has a Calm mode switch, off to begin with');
  const box = await page.locator('.pm-stcalm').boundingBox();
  check(box.x >= 0 && box.x + box.width <= 384, 'it fits on the screen');
  await sw.check(); await wait(200);
  await page.click('.pm-stdone'); await wait(500);
  const m = await motion();
  check(await has('pm-calm') && (await dbg()).calm, 'switching it on makes the space calm');
  check(m.icon === 'none' && m.bot === 'none' && (await moves()) < 0.2, 'nothing floats or bobs in calm mode');
  check(!(await page.evaluate(() => window.pineSpace.shoot())), 'no shooting stars in calm mode');
  await dbg({ weather: 'snow' }); await wait(1600);
  check((await page.evaluate(() => document.querySelector('.pm-spacepage').dataset.weather || '')) === '', 'no snow or rain drawn over the space in calm mode');
  await dbg({ weather: '' });
  check(same(home, await places()), 'no app moves');
  await shot('smooth-calm');
  // Opening an app does not fly in calm mode.
  await page.evaluate(() => { window.__fl = 0; new MutationObserver(l => l.forEach(m => m.addedNodes.forEach(n => { if (n.classList && (n.classList.contains('pm-pic') || n.classList.contains('pm-flyin'))) window.__fl++; }))).observe(document.querySelector('#pine-root'), { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] }); });
  await page.click('.pm-spacepage .p-app[data-app=notes]', { force: true }); await page.waitForSelector('.p-page'); await wait(500);
  check(!(await page.evaluate(() => window.__fl || document.querySelectorAll('.pm-pic, .pm-flyin').length)), 'opening an app does not fly in calm mode');
  await send({ type: 'back' }); await wait(700);
  check(await has('pm-calm'), 'calm mode stays after leaving and coming back');
  await dbg({ calm: false }); await wait(200);
  const back = await motion();
  check(!(await has('pm-calm')) && back.icon !== 'none', 'switching it off brings the motion back'); }

// The phone's own "reduce motion" setting turns calm on by itself.
{ await page.evaluate(() => window.pineSpace.debug({ calm: null }));
  await page.emulateMedia({ reducedMotion: 'reduce' }); await wait(2300);
  check((await dbg()).calm && await has('pm-calm'), "the phone's reduce-motion setting makes the space calm by itself");
  await page.emulateMedia({ reducedMotion: 'no-preference' }); await wait(2300);
  check(!(await has('pm-calm')), 'and it lifts with the setting'); }

await browser.close(); proc.kill();
