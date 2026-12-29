// Make Joy Space yours: arrange a screen's apps in a shape and undo it, set the size of icons and
// names, give a screen your own photo as its sky, and stand landmarks around it (space.js).
// Everything here starts with the owner; no app moves unless they asked.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space_yours.mjs <path to webview_host> [screenshot dir]
// PINE_TEXT=1.5 stands in for a phone with large text.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-yours-'));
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
  const out = {}; document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere)').forEach(b => { const r = b.querySelector('i').parentElement.getBoundingClientRect(); out[b.dataset.key] = [Math.round(r.left + r.width / 2), Math.round(r.top)]; }); return out;
});
const same = (a, b) => Object.keys(a).every(k => b[k] && Math.abs(a[k][0] - b[k][0]) <= 3 && Math.abs(a[k][1] - b[k][1]) <= 3);
// The nearest two apps are to each other, in pixels.
const apart = p => { const v = Object.values(p); let d = 1e9; for (let i = 0; i < v.length; i++) for (let j = i + 1; j < v.length; j++) d = Math.min(d, Math.hypot(v[i][0] - v[j][0], v[i][1] - v[j][1])); return Math.round(d); };
const still = async () => { let last = await places(); for (let k = 0; k < 40; k++) { await page.waitForTimeout(150); const now = await places(); if (same(last, now)) return now; last = now; } return last; };
const studio = async () => { const r = await page.locator('.pm-sbot svg').boundingBox(); await page.mouse.move(r.x + r.width / 2, r.y + r.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await page.waitForSelector('.pm-studio'); await wait(300); };
if (big > 1) await send({ type: 'back' });
await wait(1500);
const home = await still();

// Arrange on request: every shape gives each app its own spot, and Undo puts them all back.
for (const shape of ['spiral', 'rows', 'kind', 'ring']) {
  check(await page.evaluate(s => window.pineSpace.arrange(s), shape), `arranging in ${shape}`);
  const now = await still(), n = Object.keys(now).length;
  check(n === Object.keys(home).length && apart(now) >= 34, `${shape}: all ${n} apps are there, each on its own spot (nearest two ${apart(now)} px apart)`);
  check(await page.isVisible('.pm-undo'), `${shape}: Undo is offered`);
  await shot('yours-' + shape);
  await send({ type: 'back' }); await wait(600);
  { const again = await still(); if (!same(now, again)) console.log(JSON.stringify(now) + '\n' + JSON.stringify(again)); check(same(now, again), `${shape}: the arrangement is saved`); }
  check(await page.evaluate(() => window.pineSpace.undo()), `${shape}: Undo works, also after the screen redrew`);
  { const back = await still(); if (!same(home, back)) console.log(JSON.stringify(home) + '\n' + JSON.stringify(back)); check(same(home, back), `${shape}: Undo puts every app back where it was`); }
  check(!(await page.locator('.pm-undo').count()), `${shape}: and Undo goes away`);
  await send({ type: 'back' }); await wait(600);
  check(same(home, await still()), `${shape}: back for good after a redraw`);
}

// From the studio (hold the character): the buttons are there and one tap arranges.
{ await studio();
  const shapes = await page.locator('.pm-starrange button').evaluateAll(l => l.map(b => b.dataset.shape).join());
  check(shapes === 'ring,spiral,rows,kind', `the studio offers rings, a spiral, rows and by kind (${shapes})`);
  await page.locator('.pm-starrange button[data-shape=spiral]').scrollIntoViewIfNeeded();
  await page.click('.pm-starrange button[data-shape=spiral]'); await wait(400);
  check(!(await page.locator('.pm-studio').count()) && await page.isVisible('.pm-undo'), 'one tap arranges and shows Undo on the screen');
  const u = await page.locator('.pm-undo').boundingBox();
  check(u.height >= 44 && u.x >= 0 && u.x + u.width <= 384, 'Undo is big enough to tap and fits');
  await still(); await page.click('.pm-undo'); await wait(300);
  check(same(home, await still()), 'tapping Undo puts every app back'); }

// Size: the sliders make icons and names bigger, and it stays that way.
{ const size = () => page.evaluate(() => { const b = document.querySelector('.pm-spacepage .p-app[data-app=calendar]'), s = b.getBoundingClientRect().width / b.offsetWidth; return { icon: b.querySelector('i').getBoundingClientRect().width / s, name: parseFloat(getComputedStyle(b.querySelector('span')).fontSize) }; });
  const set = (what, v) => page.evaluate(([what, v]) => { const sl = document.querySelector('#pm-stsize-' + what); sl.value = v; sl.dispatchEvent(new Event('input', { bubbles: true })); return [+sl.min, +sl.max]; }, [what, v]);
  const was = await size();
  await studio();
  const range = await set('icon', 1.25); await set('name', 1.3);
  await page.click('.pm-stdone'); await wait(500);
  const now = await size();
  check(Math.abs(now.icon / was.icon - 1.25) < 0.04, `icons grow with the slider (${was.icon.toFixed(0)} to ${now.icon.toFixed(0)} px)`);
  if (big === 1) check(Math.abs(now.name / was.name - 1.3) < 0.04, `names grow with the slider (${was.name} to ${now.name} px)`);
  check(range[0] >= 0.8 && range[1] <= 1.3, 'within sensible limits');
  check(same(home, await still()), 'no app moves when the size changes');
  await shot('yours-big');
  await send({ type: 'back' }); await wait(600);
  const kept = await size();
  check(Math.abs(kept.icon - now.icon) < 1, 'the size stays after a redraw');
  await studio(); await set('icon', 1); await set('name', 1); await page.click('.pm-stdone'); await wait(400);
  check(Math.abs((await size()).icon - was.icon) < 1, 'and goes back when the slider does'); }

// Landmarks: decorations beyond the apps. They can't be tapped by mistake and no app moves for them.
{ await studio();
  await page.locator('.pm-stmarks').scrollIntoViewIfNeeded();
  for (const k of [0, 1, 2]) await page.locator('.pm-stmark-add').nth(k).click();
  check(await page.locator('.pm-stmark-del').count() === 3, 'three landmarks added in the studio');
  await page.click('.pm-stdone'); await wait(500);
  const m = await page.evaluate(() => [...document.querySelectorAll('.pm-spacepage .pm-mark')].map(e => [getComputedStyle(e).pointerEvents, e.textContent.length > 0]));
  check(m.length === 3 && m.every(x => x[0] === 'none' && x[1]), 'they stand in the space and let taps through');
  check(same(home, await still()), 'no app moves for a landmark');
  await shot('yours-marks');
  await send({ type: 'back' }); await wait(600);
  check(await page.locator('.pm-spacepage .pm-mark').count() === 3, 'they stay after a redraw');
  await studio(); await page.locator('.pm-stmarks').scrollIntoViewIfNeeded();
  for (const k of [0, 1, 2]) await page.locator('.pm-stmark-add').nth(k).click();
  check(await page.locator('.pm-stmark-add:disabled').count() === 8, 'six on a screen is the most');
  while (await page.locator('.pm-stmark-del').count()) await page.locator('.pm-stmark-del').first().click();
  await page.click('.pm-stdone'); await wait(400);
  check(!(await page.locator('.pm-spacepage .pm-mark').count()), 'and each can be taken away again'); }

// Your own photo as a screen's sky.
{ const jpeg = () => page.evaluate(() => { const c = document.createElement('canvas'); c.width = 120; c.height = 160; const g = c.getContext('2d'), gr = g.createLinearGradient(0, 0, 0, 160); gr.addColorStop(0, '#ff9a5c'); gr.addColorStop(1, '#3ec8ff'); g.fillStyle = gr; g.fillRect(0, 0, 120, 160); return c.toDataURL('image/jpeg', 0.8).split(',')[1]; });
  await studio();
  const chooser = page.waitForEvent('filechooser'); await page.click('.pm-stplant');
  (await chooser).setFiles([{ name: 'beach.jpg', mimeType: 'image/jpeg', buffer: Buffer.from(await jpeg(), 'base64') }]);
  await wait(2500);
  check(await page.locator('.pm-photo').count() === 1, 'a photo is planted');
  const before = await still();
  const sky = () => page.evaluate(() => { const e = document.querySelector('.pm-spacepage .pm-skyphoto'); return !e.hidden && /^url\("data:image\/jpeg/.test(e.style.backgroundImage); });
  check(!(await sky()), 'the sky is the stars to begin with');
  await page.locator('.pm-photo').first().click({ force: true }); await page.waitForSelector('.pm-lbsky'); await wait(300);
  check(/sky/.test(await page.textContent('.pm-lbsky')), 'a photo offers "Use as this screen\'s sky"');
  await page.click('.pm-lbsky'); await wait(900);
  check(await sky(), 'and it becomes the sky behind the apps');
  check(same(before, await still()), 'no app moves');
  await shot('yours-sky');
  await send({ type: 'back' }); await wait(900);
  check(await sky(), 'it stays after a redraw');
  await page.locator('.pm-photo').first().click({ force: true }); await page.waitForSelector('.pm-lbsky'); await wait(300);
  await page.click('.pm-lbsky'); await wait(600);
  check(!(await sky()), 'and it can be taken off again'); }

// The space itself never scrolls, whatever is tapped or focused (it slid every app sideways once).
{ const at = await page.evaluate(() => { const p = document.querySelector('.pm-spacepage'); p.scrollLeft = 40; p.scrollTop = 40; return new Promise(r => setTimeout(() => r([p.scrollLeft, p.scrollTop]), 150)); });
  check(at[0] === 0 && at[1] === 0, `the space can't be scrolled out of place (${at})`); }

await browser.close(); proc.kill();
