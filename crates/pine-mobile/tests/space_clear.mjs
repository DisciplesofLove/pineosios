// Joy Space is a steady place with real depth: every app stands on its own spot and only the view moves.
// Apps grow as they come near, a flick glides on, and a name that something nearer covers fades out
// (glideEye, spots and place in space.js).
// A Galaxy S24+ sized screen with doors, apps saved on top of each other, and more apps than usual.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_clear.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-clear-'));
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
// (After a frame: a space that was just redrawn is placed on the next one.)
const look = () => page.evaluate(async () => {
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const out = [], box = (who, part, e) => { const r = e.getBoundingClientRect(); if (r.width) out.push({ who, part, hush: !!e.closest('.pm-hush'), l: r.left, t: r.top, r: r.right, b: r.bottom, h: r.height, font: parseFloat(getComputedStyle(e).fontSize) * r.height / e.offsetHeight }); };
  document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => {
    if (b.style.visibility === 'hidden') return;
    const who = b.querySelector('span').textContent;
    box(who, 'icon', b.querySelector('i')); box(who, 'name', b.querySelector('span'));
    out[out.length - 1].op = +b.style.opacity;
  });
  // A name that has faded out isn't showing.
  const hushed = document.querySelectorAll('.pm-hush:not(.pm-elsewhere)').length;
  document.querySelectorAll('.pm-door:not(.pm-elsewhere)').forEach(d => { const who = 'door ' + d.querySelector('b').textContent; box(who, 'icon', d.querySelector('.pm-door-frame')); box(who, 'name', d.querySelector('b')); box(who, 'count', d.querySelector('small')); });
  const s = document.querySelector('.pm-sbot'); box('Joy', 'body', s.querySelector('svg')); box('Joy', 'words', s.querySelector('.pm-blabel'));
  const h = document.querySelector('.pm-shead').getBoundingClientRect(), a = document.querySelector('.p-ask-row').getBoundingClientRect();
  return { hushed, out: out.filter(p => p.part !== 'name' || !p.hush), top: h.bottom, bottom: a.top };
});
// The same, once the space has stopped turning (a busy machine takes longer).
const still = async () => {
  let last = await look();
  for (let k = 0; k < 40; k++) {
    await page.waitForTimeout(100);
    const now = await look();
    // Icons bob a little by themselves; names don't.
    const at = v => v.out.filter(p => p.part === 'name');
    if (at(now).length === at(last).length && at(now).every((p, n) => Math.hypot(p.l - at(last)[n].l, p.t - at(last)[n].t) < 0.3)) return now;
    last = now;
  }
  return last;
};
const hit = (p, q, by) => { const x = Math.min(p.r, q.r) - Math.max(p.l, q.l), y = Math.min(p.b, q.b) - Math.max(p.t, q.t); return x > by && y > by ? `${p.who} ${p.part} / ${q.who} ${q.part} (${x.toFixed(0)}x${y.toFixed(0)})` : ''; };
// What covers what. `icons`: only apps' icons, more than half covered (while turning, apps pass in front of each other).
const covered = (v, icons) => {
  const bad = [], out = icons ? v.out.filter(p => p.part === 'icon') : v.out;
  out.forEach((p, n) => out.slice(n + 1).forEach(q => { const area = b => (b.r - b.l) * (b.b - b.t), x = Math.min(p.r, q.r) - Math.max(p.l, q.l), y = Math.min(p.b, q.b) - Math.max(p.t, q.t);
    const h = p.who !== q.who && (!icons || (x > 0 && y > 0 && x * y > 0.5 * Math.min(area(p), area(q)))) && hit(p, q, p.part === 'icon' && q.part === 'icon' ? 5 : 8); if (h) bad.push(h); }));
  if (!icons) out.forEach(p => { if (p.l < -3 || p.r > 387 || p.t < v.top - 3 || p.b > v.bottom + 3) bad.push(`${p.who} ${p.part} is off the screen`); });
  return bad;
};
const clear = async what => {
  const v = await still(), bad = covered(v), names = v.out.filter(p => p.part === 'name');
  check(!bad.length, `${what}: nothing covers anything (${names.length} names)${bad.length ? ' ' + bad.slice(0, 6).join('; ') : ''}`);
  const small = names.filter(p => p.font < 11 || p.op < 0.79);
  check(!small.length, `${what}: every name is easy to read${small.length ? ' ' + small.map(p => p.who + ' ' + p.font.toFixed(1)).join(', ') : ''}`);
  check(v.hushed <= (big > 1 ? 5 : 2), `${what}: names are showing (${v.hushed} faded behind something nearer)`);
  return v;
};
// Each app's spot on the floor, and how far it is drawn from where the camera sees that spot.
const floor = () => page.evaluate(() => {
  const pg = document.querySelector('.pm-spacepage'), P = pg._lens(), r0 = pg.getBoundingClientRect(), spots = {};
  let off = 0;
  document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => {
    const at = pg._spot(b.dataset.key), q = P(at), m = /translate3d\(([-\d.]+)px, ([-\d.]+)px/.exec(b.style.transform);
    spots[b.dataset.key] = [at.x, at.z]; off = Math.max(off, Math.hypot(+m[1] - q.x, +m[2] - q.y));
  });
  return { spots, off };
});
const same = (a, b) => Object.keys(a).every(k => b[k] && Math.hypot(a[k][0] - b[k][0], a[k][1] - b[k][1]) < 0.02);

// Drawn again, so names are measured at the large size (a real phone has it from the start).
if (big > 1) await send({ type: 'back' });
await wait(1500);
await clear('Home as it comes');
await shot('clear-home');

// Two more screens, so two doors; and apps saved right behind the character and on each other.
const keys = await page.locator('.pm-spacepage .p-app[data-key]').evaluateAll(l => l.map(b => b.dataset.key));
await send({ type: 'home_new', key: keys[keys.length - 1] });
await send({ type: 'home_new', key: keys[keys.length - 2] });
await send({ type: 'screen_name', page: 1, name: 'Document On Outer' });
await send({ type: 'screen_name', page: 2, name: 'Google Web' });
await page.evaluate(() => window.pineSpace.go(0)); await wait(1200);
const put = {};
keys.slice(0, -2).forEach((k, n) => { put[k] = [[-0.3, -1.3], [0.6, -1.3], [0.4, -3.2], [0.5, -3.0], [-0.2, 1.2]][n] || [Math.sin(n) * 2.6, Math.cos(n) * 2.6]; });
await send({ type: 'home_spots', spots: put }); await wait(900);
await page.evaluate(() => window.pineSpace.debug({ hour: 19, weather: 'rain' })); await wait(500);
await clear('Two doors, apps saved on each other');
await shot('clear-crowded');

// Look all around, tilt and zoom: the apps stay on their spots.
const f0 = await floor();
for (let k = 1; k <= 8; k++) {
  await page.mouse.move(300, 560); await page.mouse.down(); await page.mouse.move(180, 560 + (k % 2 ? 40 : -40), { steps: 6 });
  const mid = await floor(); await page.mouse.up();
  const v = await still(), f = await floor(), bad = covered(v, true);
  check(same(f0.spots, mid.spots) && same(f0.spots, f.spots) && mid.off < 0.1 && f.off < 0.1, `turned (${k}): every app is still on its own spot`);
  check(!bad.length, `turned (${k}): no icon hides another${bad.length ? ' ' + bad.slice(0, 6).join('; ') : ''}`);
  if (k === 3) await shot('clear-turned');
}
// It has depth, and a flick glides on after the finger lets go, then rests.
{ const wide = (await still()).out.filter(p => p.part === 'icon' && !/^door/.test(p.who)).map(p => p.r - p.l);
  check(Math.max(...wide) > 1.2 * Math.min(...wide), `near apps are bigger than far ones (${Math.max(...wide).toFixed(0)} and ${Math.min(...wide).toFixed(0)})`);
  // The finger's moves are made inside the page, so how fast the machine is doesn't change them.
  // How far the space turned once it is still again, after letting go at speed or after a pause.
  const yaw = () => page.evaluate(() => window.pineSpace.debug({}).yaw);
  const swipe = async pause => {
    const from = await yaw();
    await page.evaluate(async pause => {
      const pg = document.querySelector('.pm-spacepage');
      const send = (type, x) => pg.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 77, isPrimary: true, pointerType: 'touch', clientX: x, clientY: 560 }));
      send('pointerdown', 280);
      for (let k = 1; k <= 6; k++) send('pointermove', 280 - k * 16);
      if (pause) await new Promise(r => setTimeout(r, 200));
      send('pointerup', 184);
    }, pause);
    let last = await yaw();
    for (let k = 0; k < 60; k++) { await page.waitForTimeout(150); const now = await yaw(); if (Math.abs(now - last) < 0.0001) break; last = now; }
    return Math.abs(last - from);
  };
  const held = await swipe(true), flicked = await swipe(false);
  check(held > 0.5 && held < 0.75, `letting go after a pause stops there (${held.toFixed(2)})`);
  check(flicked > held * 1.5, `a flick glides on, and comes to rest (${flicked.toFixed(2)})`);
  const f = await floor(); check(same(f0.spots, f.spots) && f.off < 0.1, 'with every app still on its own spot'); }
await page.mouse.move(192, 450); await page.mouse.wheel(0, -100); await page.mouse.wheel(0, -100); await wait(400);
{ const f = await floor(); check(same(f0.spots, f.spots) && f.off < 0.1, 'zoomed in: every app is still on its own spot'); }
await page.mouse.wheel(0, 100); await page.mouse.wheel(0, 100); await wait(3300);
{ const f = await floor(); check(same(f0.spots, f.spots) && f.off < 0.1, 'and after the screen refreshes'); }

// An app that is dropped goes there (or right beside what is there); no other app moves.
{ const key = keys[5], sel = `.pm-spacepage .p-app[data-key="${key}"]`;
  await page.evaluate(k => window.pineSpace.face(k), key); await still();
  const c = () => page.locator(sel + ' > i').evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
  const from = await c(), was = (await floor()).spots;
  // The most open ground there is.
  const others = await page.evaluate(k => [...document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere), .pm-door:not(.pm-elsewhere), .pm-sbot')].filter(b => b.dataset.key !== k).map(b => { const r = (b.querySelector('i, svg') || b).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }), key);
  let to = null, best = 0;
  for (let y = 200; y <= 540; y += 10) for (let x = 60; x <= 324; x += 10) { const d = Math.min(...others.map(o => Math.hypot(o[0] - x, o[1] - y))); if (d > best) { best = d; to = { x, y }; } }
  await page.mouse.move(from.x, from.y); await page.mouse.down(); await wait(750);
  for (let k = 1; k <= 12; k++) { await page.mouse.move(from.x + (to.x - from.x) * k / 12, from.y + (to.y - from.y) * k / 12); await page.waitForTimeout(16); }
  await wait(200); await page.mouse.up(); await still();
  const at = await c(), now = (await floor()).spots;
  check(Math.hypot(at.x - to.x, at.y - to.y) < 60, `an app goes where it is dropped (${to.x},${to.y} -> ${Math.round(at.x)},${Math.round(at.y)})`);
  delete was[key]; check(same(was, now), 'and no other app moves'); }

// A full screen: every app there is.
await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer');
const more = await page.locator('.pm-drawer .pm-sapp[data-app]').evaluateAll(l => l.map(b => b.dataset.app));
await page.click('.pm-dclose'); await wait(400);
for (const app of more) if (!keys.includes('app:' + app)) await page.evaluate(a => window.pine.send({ type: 'home_add', key: 'app:' + a }), app).then(() => wait(150));
await wait(1500);
{ const v = await still(), bad = covered(v, true);
  check(!bad.length, `A full screen: no icon hides another${bad.length ? ' ' + bad.slice(0, 6).join('; ') : ''}`); }
await shot('clear-full');

await browser.close(); proc.kill();
