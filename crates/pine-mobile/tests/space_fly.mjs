// Opening an app flies into its icon and Back flies out again (fly and picture in bridge.js);
// a door pours light as you go through, two taps on open space bring the view back to where it
// starts, and tilting past the end gives a little and springs back (space.js).
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_fly.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-fly-'));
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

// Everything showing, as boxes: icons, names, doors, and the character with its words and a line of speech.

const mid = sel => page.locator(sel).evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
const eye = () => page.evaluate(() => window.pineSpace.debug({}));
// Once the view has stopped moving.
const still = async () => { let last = await eye(); for (let k = 0; k < 60; k++) { await page.waitForTimeout(120); const now = await eye(); if (Math.abs(now.yaw - last.yaw) + Math.abs(now.tilt - last.tilt) + Math.abs(now.zoom - last.zoom) < 0.0005) return now; last = now; } return last; };
// Where every app stands on the screen (the tile itself: its icon bobs a few pixels on the spot).
const places = () => page.evaluate(async () => {
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const out = {}; document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => { const r = b.getBoundingClientRect(); out[b.dataset.key] = [Math.round(r.left), Math.round(r.top)]; }); return out;
});
const same = (a, b) => Object.keys(a).length === Object.keys(b).length && Object.keys(a).every(k => b[k] && Math.abs(a[k][0] - b[k][0]) <= 3 && Math.abs(a[k][1] - b[k][1]) <= 3);
// What is in flight right now, read in the same instant the screen changes.
await page.evaluate(() => {
  window.flights = [];
  new MutationObserver(() => {
    const p = document.querySelector('.p-page.pm-flyin'), pics = document.querySelectorAll('.pm-pic');
    if (!p && !pics.length) return;
    window.flights.push({ flyin: !!p, fx: p ? parseFloat(p.style.getPropertyValue('--fx')) : null, fy: p ? parseFloat(p.style.getPropertyValue('--fy')) : null,
      pics: pics.length, over: document.querySelectorAll('.pm-pic-over').length, zoom: window.pineSpace.debug({}).zoom, home: !!document.querySelector('.pm-spacepage'),
      twins: document.querySelectorAll('.pm-spacepage .p-app[data-app=calendar]').length + document.querySelectorAll('.p-back').length });
  }).observe(document.getElementById('pine-root'), { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] });
  window.buzzes = []; navigator.vibrate = ms => { window.buzzes.push(ms); return true; };
});
const flights = () => page.evaluate(() => window.flights.splice(0));

if (big > 1) await send({ type: 'back' });
await wait(1500); await still();
const home = await places();

// Tap an app: it opens out of its own icon, with the space still there behind it.
const cal = '.pm-spacepage .p-app[data-app=calendar] > i';
{ const at = await mid(cal);
  await page.mouse.click(at.x, at.y); await page.waitForSelector('.p-page');
  const f = (await flights()).find(f => f.flyin);
  check(!!f, 'tapping an app flies into it');
  check(f && Math.hypot(f.fx - at.x, f.fy - at.y) < 6, `out of its own icon (${f && Math.round(f.fx)},${f && Math.round(f.fy)} for ${Math.round(at.x)},${Math.round(at.y)})`);
  check(f && f.pics === 1 && !f.over, 'with the space still showing behind it');
  check(f && f.twins === 1, 'and that picture of the space is not a second screen: nothing in it can be found or tapped');
  await wait(700);
  check(!(await page.locator('.pm-pic').count()) && !(await page.locator('.pm-flyin').count()), 'once it is open the picture is gone');
  check(await page.isVisible('.p-page >> text=Today'), 'and the app works'); }

// Back: it shrinks into the icon again, and the space glides out to exactly where it was.
{ await page.click('.p-back'); await page.waitForSelector('.pm-spacepage');
  const f = (await flights()).find(f => f.over), z = f ? f.zoom : 0;
  check(!!f && f.home, 'Back flies out of the app, over the space');
  check(f && f.twins === 1, 'the app that is leaving cannot be tapped again');
  const rest = await still();
  check(z > rest.zoom * 1.05, `the space starts close and glides out (${z.toFixed(2)} to ${rest.zoom.toFixed(2)})`);
  check(!(await page.locator('.pm-pic').count()), 'then the picture is gone');
  { const now = await places(); if (!same(home, now)) console.log(JSON.stringify(home), JSON.stringify(now)); check(same(home, now), 'and every app is where it was'); } }

// From All apps too; a quiet refresh never flies.
{ await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer'); await wait(300);
  const at = await mid('.pm-drawer .pm-sapp[data-app=notes]'); await flights();
  await page.mouse.click(at.x, at.y); await page.waitForSelector('.p-page');
  check((await flights()).some(f => f.flyin), 'an app opened from All apps flies in too');
  await wait(1500); await flights();
  await send({ type: 'refresh' });
  check(!(await flights()).length, 'a refresh while an app is open does not fly');
  await page.click('.p-back'); await page.waitForSelector('.pm-spacepage'); await wait(600);
  if (await page.locator('.pm-drawer').count()) { await page.click('.pm-dclose'); await wait(400); } }

// Someone who asked their phone for less motion: it just opens.
{ await page.emulateMedia({ reducedMotion: 'reduce' }); await still(); await flights();
  const at = await mid(cal); await page.mouse.click(at.x, at.y); await page.waitForSelector('.p-page'); await wait(200);
  await page.click('.p-back'); await page.waitForSelector('.pm-spacepage'); await wait(300);
  check(!(await flights()).length, 'with reduced motion nothing flies');
  await page.emulateMedia({ reducedMotion: 'no-preference' }); }

// Open space: somewhere with no app, door, photo or character under it.
const open = () => page.evaluate(() => {
  for (let y = 250; y < 560; y += 12) for (let x = 20; x < 364; x += 12) {
    const clear = [[0, 0], [-18, 0], [18, 0], [0, -18], [0, 18]].every(([dx, dy]) => { const e = document.elementFromPoint(x + dx, y + dy); return e && e.closest('.pm-spacepage') && !e.closest('.pm-st, .pm-door, .pm-sbot, .pm-photo, .pm-host, button'); });
    if (clear) return { x, y };
  }
  return null;
});
// Two taps on open space: the view comes back to where it starts.
{ await still(); const start = await eye();
  await page.mouse.move(300, 600); await page.mouse.down(); await page.mouse.move(170, 520, { steps: 8 }); await wait(250); await page.mouse.up();
  const turned = await still();
  check(Math.abs(turned.yaw - start.yaw) > 0.3, `the view turns (${(turned.yaw - start.yaw).toFixed(2)})`);
  const p = await open(); check(!!p, 'there is open space to tap');
  await page.mouse.click(p.x, p.y); await wait(500);
  const one = await still();
  check(Math.abs(one.yaw - turned.yaw) < 0.01, 'one tap on open space changes nothing');
  await wait(400); await page.mouse.click(p.x, p.y); await page.waitForTimeout(110); await page.mouse.click(p.x, p.y);
  const back = await still(), turn = Math.PI * 2, off = Math.abs(back.yaw - Math.round(back.yaw / turn) * turn);
  check(off < 0.02 && Math.abs(back.tilt) < 0.02, `two taps bring the view back to the start (${off.toFixed(3)}, tilt ${back.tilt.toFixed(3)})`);
  check(same(home, await places()), 'with every app where it started'); }

// Tilting past the end gives a little, and springs back when let go.
{ const p0 = await open(); await page.mouse.move(p0.x, 240); await page.mouse.down(); await page.mouse.move(p0.x, 570, { steps: 20 }); await wait(700);
  const pulled = (await eye()).tilt;
  await page.mouse.up(); const rest = await still();
  check(pulled > 1.25 && pulled <= 1.56, `pulled past the end it gives a little (${pulled.toFixed(2)})`);
  check(rest.tilt <= 1.21 && rest.tilt > 1.1, `and springs back when let go (${rest.tilt.toFixed(2)})`);
  const p = await open(); if (p) { await page.mouse.click(p.x, p.y); await page.waitForTimeout(110); await page.mouse.click(p.x, p.y); } await still(); }

// A door pours light as you go through it, with a small buzz.
{ const keys = Object.keys(home);
  await send({ type: 'home_new', key: keys[keys.length - 1] }); await wait(800); await still();
  await page.evaluate(() => { window.buzzes.length = 0; window.warps = 0; new MutationObserver(l => l.forEach(m => m.addedNodes.forEach(n => { if (n.classList && n.classList.contains('pm-warp')) window.warps++; }))).observe(document.getElementById('pine-root'), { childList: true, subtree: true }); });
  const door = '.pm-door:not(.pm-elsewhere)';
  check(await page.locator(door).count() === 1, 'a second screen makes a door');
  let at = null; for (let k = 0; k < 30; k++) { at = await page.locator(door).evaluate(d => { const r = d.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, e = document.elementFromPoint(x, y); return e && d.contains(e) ? { x, y } : null; }); if (at) break; await page.waitForTimeout(150); }
  if (!at) { await page.evaluate(() => { const b = document.querySelector('.pm-door:not(.pm-elsewhere)'); window.pineSpace.face && b.dataset.key && window.pineSpace.face(b.dataset.key); }); await still(); at = await mid(door); }
  await page.mouse.click(at.x, at.y); await wait(250);
  if (shots) await shot('fly-door');
  check(await page.evaluate(() => window.warps) === 1, 'light pours out of the door on the way through');
  check((await page.evaluate(() => window.buzzes)).length === 1, 'with one small buzz');
  await wait(1600);
  check(!(await page.locator('.pm-warp').count()), 'and the light is gone on the other side');
  check((await page.textContent('.pm-stab[data-tab=space]')) !== 'Home', 'on the other screen'); }

await browser.close(); proc.kill();
