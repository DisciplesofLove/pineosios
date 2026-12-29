// Nothing in Joy Space covers anything else, and every name is easy to read (space.js tidyUp).
// A Galaxy S24+ sized screen with doors, apps put on top of each other, and more apps than usual.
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
  const out = [], box = (who, part, e) => { const r = e.getBoundingClientRect(); if (r.width) out.push({ who, part, l: r.left, t: r.top, r: r.right, b: r.bottom, h: r.height, font: parseFloat(getComputedStyle(e).fontSize) * r.height / e.offsetHeight }); };
  document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => {
    if (b.style.visibility === 'hidden') return;
    const who = b.querySelector('span').textContent;
    box(who, 'icon', b.querySelector('i')); box(who, 'name', b.querySelector('span'));
    out[out.length - 1].op = +b.style.opacity;
  });
  document.querySelectorAll('.pm-door:not(.pm-elsewhere)').forEach(d => { const who = 'door ' + d.querySelector('b').textContent; box(who, 'icon', d.querySelector('.pm-door-frame')); box(who, 'name', d.querySelector('b')); box(who, 'count', d.querySelector('small')); });
  const s = document.querySelector('.pm-sbot'); box('Joy', 'body', s.querySelector('svg')); box('Joy', 'words', s.querySelector('.pm-blabel'));
  const h = document.querySelector('.pm-shead').getBoundingClientRect(), a = document.querySelector('.p-ask-row').getBoundingClientRect();
  return { out, top: h.bottom, bottom: a.top };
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
const covered = v => {
  const bad = [];
  v.out.forEach((p, n) => v.out.slice(n + 1).forEach(q => {
    if (p.who === q.who) return;
    const x = Math.min(p.r, q.r) - Math.max(p.l, q.l), y = Math.min(p.b, q.b) - Math.max(p.t, q.t);
    if (x > 1.5 && y > 1.5) bad.push(`${p.who} ${p.part} / ${q.who} ${q.part} (${x.toFixed(0)}x${y.toFixed(0)})`);
  }));
  v.out.forEach(p => { if (p.l < -1 || p.r > 385 || p.t < v.top - 3 || p.b > v.bottom + 3) bad.push(`${p.who} ${p.part} is off the open part`); });
  return bad;
};
const clear = async what => {
  const v = await still(), bad = covered(v), names = v.out.filter(p => p.part === 'name');
  check(!bad.length, `${what}: nothing covers anything (${names.length} names)${bad.length ? ' ' + bad.slice(0, 6).join('; ') : ''}`);
  const small = names.filter(p => p.font < 13 || p.op < 0.85);
  check(!small.length, `${what}: every name is at least 13 px and bright${small.length ? ' ' + small.map(p => p.who + ' ' + p.font.toFixed(1)).join(', ') : ''}`);
  return v;
};

// Drawn again, so names are measured at the large size (a real phone has it from the start).
if (big > 1) await send({ type: 'back' });
await wait(1500);
await clear('Home as it comes');
await shot('clear-home');

// Two more screens, so two doors; and apps put right behind the character and on each other.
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
const v = await clear('Two doors, apps put on each other');
await shot('clear-crowded');
await wait(3300);
const again = await look();
check(again.out.filter(p => p.part === 'name').every((p, n) => { const q = v.out.filter(o => o.part === 'name')[n]; return Math.hypot(p.l - q.l, p.t - q.t) < 2; }), 'nothing drifts while nobody touches it');

// All the way round, and tilted.
for (let k = 1; k <= 8; k++) {
  await page.mouse.move(300, 560); await page.mouse.down(); await page.mouse.move(180, 560 + (k % 2 ? 40 : -40), { steps: 6 }); await wait(120); await page.mouse.up();
  await wait(1300);
  const bad = covered(await still());
  check(!bad.length, `turned (${k}): nothing covers anything${bad.length ? ' ' + bad.slice(0, 6).join('; ') : ''}`);
}
await shot('clear-turned');

// An app dropped on open ground stays under the finger; the others make room.
{ const sel = `.pm-spacepage .p-app[data-key="${keys[5]}"]`;
  await page.evaluate(k => window.pineSpace.face(k), keys[5]); await wait(900);
  const c = () => page.locator(sel + ' > i').evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
  const from = await c();
  const moving = await page.locator(sel + ' > span').textContent();
  // Open ground: no app, door or character close by.
  const v0 = (await look()).out.filter(p => p.who !== moving), far = (x, y) => Math.min(...v0.map(p => Math.hypot(Math.max(p.l - x, 0, x - p.r), Math.max(p.t - y, 0, y - p.b))));
  let to = null, best = 0;
  for (let y = 200; y <= 590; y += 10) for (let x = 60; x <= 324; x += 10) { const d = Math.min(30, far(x, y)); if (d > best) { best = d; to = { x, y }; } }
  await page.mouse.move(from.x, from.y); await page.mouse.down(); await wait(750);
  for (let k = 1; k <= 12; k++) { await page.mouse.move(from.x + (to.x - from.x) * k / 12, from.y + (to.y - from.y) * k / 12); await page.waitForTimeout(16); }
  const up = await page.locator(sel).evaluate(b => b.classList.contains('pm-lifted'));
  await wait(200); await page.mouse.up(); await wait(1200);
  const at = await c();
  check(Math.hypot(at.x - to.x, at.y - to.y) < 45, `an app stays where it is dropped (lifted ${up}, ${to.x},${to.y} -> ${Math.round(at.x)},${Math.round(at.y)})`);
  await clear('After a drop'); }

// A full screen: every app there is.
await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer');
const more = await page.locator('.pm-drawer .pm-sapp[data-app]').evaluateAll(l => l.map(b => b.dataset.app));
await page.click('.pm-dclose'); await wait(400);
for (const app of more) if (!keys.includes('app:' + app)) await page.evaluate(a => window.pine.send({ type: 'home_add', key: 'app:' + a }), app).then(() => wait(150));
await wait(1500);
await page.evaluate(() => window.pineSpace.go(0)); await wait(1500);
await clear('A full screen');
await shot('clear-full');

await browser.close(); proc.kill();
