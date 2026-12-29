// Drives the Joy Space home screen (space.js). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-space-'));
const notesFile = join(data, 'notes.json');
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_FILES: join(data, 'Files'), PINEOS_TEST_NOTES: notesFile } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 360, height: 780 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  sent.push(JSON.parse(json));
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
});
// WhatsApp's website icon (the test page has no WhatsApp app); other sites are not reached.
const greenPng = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAKklEQVR4nGNQvZxGU8QwasGoBaMWjFowasGoBaMWjFowasGoBaMWDBULAHl4eExXk82dAAAAAElFTkSuQmCC', 'base64');
await page.route('https://web.whatsapp.com/**', r => r.fulfill({ status: 200, contentType: 'image/png', body: greenPng }));
await page.route(/^https:\/\/(?!web\.whatsapp\.com)/, r => r.abort());
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
// PINE_TEXT=1.5 stands in for a phone with large text (Terry's is at 1.5): tile names grow.
if (process.env.PINE_TEXT) await page.addStyleTag({ content: `.pm-spacepage .p-app.pm-st>span{font-size:${12.5 * process.env.PINE_TEXT}px!important}.pm-spacepage .pm-sub{font-size:${9.5 * process.env.PINE_TEXT}px!important}` });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && (!process.env.SHOT_ONLY || new RegExp(process.env.SHOT_ONLY).test(name)) && page.screenshot({ path: `${shots}/${name}.png` });
// Slower machines (GitHub's runners) set PINE_TEST_SLOW, e.g. 3, to give each step longer.
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(400 * slow);
// Where an icon is once the space has stopped turning to it: a slow machine is still mid-turn after a fixed wait.
const stillBox = async sel => {
  let last = await page.locator(sel).boundingBox();
  for (let i = 0; i < 50; i++) {
    await page.waitForTimeout(100);
    const now = await page.locator(sel).boundingBox();
    if (now && last && Math.abs(now.x - last.x) < 0.5 && Math.abs(now.y - last.y) < 0.5) return now;
    last = now;
  }
  return last;
};
await settle();

check(await page.isVisible('.pm-spacepage'), 'home is Joy Space');
check(await page.isVisible('.pm-sbot'), 'ATOM is in the middle');
const tiles = await page.locator('.pm-spacepage .p-app').count();
check(tiles >= 10, `the apps float in the space (${tiles})`);
check(await page.isVisible('.pm-shead >> text=Joy Space'), 'the bar says Joy Space');
check((await page.textContent('.p-ask span')).trim() === 'Ask Joy anything', 'ask bar just asks Joy');
await shot('space-home');

// Drag to look: tiles move, nothing opens.
const before = await page.locator('.pm-spacepage .p-app[data-app=clock]').boundingBox();
const sentBefore = sent.length;
await page.mouse.move(250, 420); await page.mouse.down(); await page.mouse.move(150, 430, { steps: 8 }); await page.mouse.up();
await page.waitForTimeout(700);
const after = await page.locator('.pm-spacepage .p-app[data-app=clock]').boundingBox();
// (Either way: with large text an app that swings round can end up mostly lower, not sideways.)
check(Math.hypot(before.x - after.x, before.y - after.y) > 20, 'dragging turns the space');
check(sent.slice(sentBefore).every(a => a.type === 'refresh' || a.type === 'blob'), `a drag opens nothing ${JSON.stringify(sent.slice(sentBefore).filter(a => a.type !== 'refresh'))}`);
check(await page.isHidden('.pm-shint'), 'the hint goes after the first drag');
await shot('space-turned');

// Tap a tile to open it.
await page.click('.pm-spacepage .p-app[data-app=clock]', { force: true });
await page.waitForSelector('.p-page'); await settle();
check(sent.some(a => a.type === 'open' && a.app === 'clock'), 'tapping Clock opens it');
await page.evaluate(() => window.pine.send({ type: 'back' })); await settle();
check(await page.isVisible('.pm-spacepage'), 'back to the space');

// Tap ATOM: Joy opens.
await page.click('.pm-sbot svg');
await page.waitForSelector('.p-sheet'); await settle();
check(sent.some(a => a.type === 'open_joy'), 'tapping ATOM opens Joy');
await page.fill('#joy-input', 'what time is it');
await page.keyboard.press('Enter');
await page.waitForTimeout(1200);
check((await page.locator('.p-msg.joy').count()) > 0, 'Joy answers from the space');
await shot('space-joy');
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(600);

// Ask bar opens Joy too; Talk starts the voice.
await page.click('.p-ask span');
await page.waitForSelector('.p-sheet'); await settle();
check(true, 'ask bar opens Joy');
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(600);

// My day tab, and back.
const myday = page.locator('.pm-stab[data-tab=today]');
if (await myday.count()) {
  await myday.click(); await page.waitForTimeout(500);
  check(await page.evaluate(() => document.getElementById('pine-root').classList.contains('pm-on-today')), 'My day shows the rundown');
  await shot('space-myday');
  await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(500);
  check(!(await page.evaluate(() => document.getElementById('pine-root').classList.contains('pm-on-today'))), 'Home goes back to the space');
}

// All apps.
await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer');
check(true, 'All apps opens the drawer');
await page.click('.pm-dclose'); await settle();

// Take an app off the home screen, then put it back from All apps.
// Bring an app in front of the finger before a press: turn the space to it, wait until it stops, and
// make sure it is really the thing under that point. On a slow machine the turn can start late, so
// the app looked still while it was under the header and the press landed on the header instead.
const reach = async sel => {
  let bx = null;
  for (let tries = 0; tries < 4; tries++) {
    await page.evaluate(s => { const b = document.querySelector(s); if (b && b.dataset.key) window.pineSpace.face(b.dataset.key); }, sel); await page.waitForTimeout(450 * slow);
    bx = await stillBox(sel + ' > i');
    const onTop = bx && await page.evaluate(([s, x, y]) => { const e = document.elementFromPoint(x, y), b = document.querySelector(s); return !!(e && b && b.contains(e)); }, [sel, bx.x + bx.width / 2, bx.y + bx.height / 2]);
    if (onTop) break;
  }
  return bx;
};
const hold = async sel => {
  const bx = await reach(sel);
  await page.mouse.move(bx.x + bx.width / 2, bx.y + bx.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await settle();
  if (!(await page.isVisible('.pm-send'))) console.log('HOLD-DEBUG', sel, JSON.stringify(sent.slice(-4)), await page.evaluate(([x, y]) => { const e = document.elementFromPoint(x, y); return e && (e.className + ' ' + (e.closest('[data-key]') || {}).dataset?.key); }, [bx.x + bx.width / 2, bx.y + bx.height / 2]));
};
await hold('.pm-spacepage .p-app[data-app=calc]');
await page.click('.pm-send >> text=Remove from home screen');
// Catch the toast as it shows: on a slow machine the next refresh can clear it before a fixed wait ends.
const offToast = await page.waitForSelector('.p-toast >> text=still in All apps', { timeout: 5000 }).then(() => true, () => false);
await settle();
check(!(await page.locator('.pm-spacepage .p-app[data-app=calc]').count()) && offToast, 'Calculator comes off the home screen');
await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer .pm-sapp[data-app=calc]');
{ const bx = await page.locator('.pm-sapp[data-app=calc] i').boundingBox();
  await page.mouse.move(bx.x + bx.width / 2, bx.y + bx.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await settle(); }
check(await page.isVisible('.pm-msheet >> text=Add to home screen') && !(await page.isVisible('.p-page')), 'press and hold in All apps offers Add to home screen');
await page.click('.pm-addhome'); await settle();
check((await page.locator('.pm-spacepage .p-app[data-app=calc]').count()) === 1 && !(await page.isVisible('.pm-drawer')), 'Calculator is back on the home screen');
// A Craft app that isn't on the home screen yet.
await page.click('.pm-shead .pm-all'); await page.waitForSelector('.pm-drawer .pm-sapp[data-app=writer]');
{ const bx = await page.locator('.pm-sapp[data-app=writer] i').boundingBox();
  await page.mouse.move(bx.x + bx.width / 2, bx.y + bx.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await settle(); }
await page.click('.pm-addhome'); await settle();
check((await page.locator('.pm-spacepage .p-app[data-app=writer]').count()) === 1, 'Writer can be put on the home screen');
await hold('.pm-spacepage .p-app[data-app=writer]');
await page.click('.pm-send >> text=Remove from home screen'); await settle();
check(!(await page.locator('.pm-spacepage .p-app[data-app=writer]').count()), 'and taken off again');

// Portals: an app moved to a new screen; a door leads there and back.
const tapDoor = async name => {
  // Doors drift with the space: tap only once the door has stopped and is the thing under the point.
  const find = () => page.evaluate(n => {
    const d = [...document.querySelectorAll('.pm-door:not(.pm-elsewhere)')].find(d => d.querySelector('b').textContent === n); if (!d) return null;
    const r = d.getBoundingClientRect(); if (!r.width) return null;
    const x = r.left + r.width / 2, y = r.top + r.height / 2, e = document.elementFromPoint(x, y);
    return { x, y, onTop: !!(e && d.contains(e)) };
  }, name);
  let at = null, last = null;
  for (let k = 0; k < 40; k++) {
    const now = await find();
    if (now && now.onTop && last && Math.abs(now.x - last.x) < 1 && Math.abs(now.y - last.y) < 1) { at = now; break; }
    last = now; await page.waitForTimeout(100 * slow);
  }
  at = at || last;
  if (!at) return console.log('no door', name);
  await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.waitForTimeout(60); await page.mouse.up();
};
check(!(await page.locator('.pm-door:visible').count()), 'one screen: no doors');
await hold('.pm-spacepage .p-app[data-app=clock]');
await page.click('.pm-send >> text=Move to a new screen'); await page.waitForTimeout(700);
check(await page.isVisible('.pm-spacepage .p-app[data-app=clock]') && !(await page.isVisible('.pm-spacepage .p-app[data-app=notes]')) && (await page.textContent('.pm-stab[data-tab=space]')) === 'Screen 2', 'the space follows Clock to Screen 2');
await shot('space-screen2');
check(await page.isVisible('.pm-door >> text=Home'), 'Screen 2 has a door back Home');
await tapDoor('Home'); await page.waitForTimeout(800);
check(await page.isVisible('.pm-spacepage .p-app[data-app=notes]') && !(await page.isVisible('.pm-spacepage .p-app[data-app=clock]')) && (await page.textContent('.pm-stab[data-tab=space]')) === 'Home', 'stepping through the door goes Home');
check(await page.isVisible('.pm-door >> text=Screen 2') && (await page.textContent('.pm-door:not(.pm-elsewhere) small')).startsWith('1 app'), 'Home has a door to Screen 2');
await shot('space-doors');
await tapDoor('Screen 2'); await page.waitForTimeout(800);
check(await page.isVisible('.pm-spacepage .p-app[data-app=clock]'), 'and through it to Screen 2');
await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(800);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Home', 'the Home tab goes back to the first screen');
await hold('.pm-spacepage .p-app[data-app=clock]');
await page.click('.pm-send >> text=Move to Home'); await page.waitForTimeout(700);
check(!(await page.locator('.pm-door:visible').count()), 'moving it back removes Screen 2 and its door');

// Press and hold, then drag: the app goes where it is dropped and stays there.
const mid = sel => page.locator(sel).evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
const drag = async (sel, to, shotName) => {
  await reach(sel);
  const from = await mid(sel + ' > i');
  await page.mouse.move(from.x, from.y); await page.mouse.down(); await page.waitForTimeout(750);
  // Where to drop it is read once the app is lifted: on a busy machine the view can still be gliding to a stop before that.
  if (typeof to === 'function') to = await to();
  const lifted = await page.locator(sel).evaluate(b => b.classList.contains('pm-lifted'));
  for (let k = 1; k <= 12; k++) { await page.mouse.move(from.x + (to.x - from.x) * k / 12, from.y + (to.y - from.y) * k / 12); await page.waitForTimeout(16); }
  if (shotName) await shot(shotName);
  await page.mouse.up(); await page.waitForTimeout(900);
  return lifted;
};
const n0 = sent.length;
// The most open ground on the screen (on top of another app it would make a group).
let open = null;
const openGround = async () => open = await page.evaluate(() => {
  const all = [...document.querySelectorAll('.pm-spacepage .p-app.pm-st:not(.pm-elsewhere) > i, .pm-door:not(.pm-elsewhere), .pm-sbot, .pm-sbot .pm-blabel')].map(b => { const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
  let to = null, best = 0;
  for (let y = 220; y <= 510; y += 10) for (let x = 60; x <= 300; x += 10) { const d = Math.min(...all.map(o => Math.hypot(o[0] - x, o[1] - y))); if (d > best) { best = d; to = { x, y }; } }
  return to;
});
check(await drag('.pm-spacepage .p-app[data-app=notes]', openGround, 'space-drag'), 'holding an app lifts it');
{ const at = await mid('.pm-spacepage .p-app[data-app=notes]');
  check(Math.hypot(at.x - open.x, at.y - open.y) < 60 && !(await page.isVisible('.pm-msheet')), `it lands where it is dropped (${Math.round(at.x)},${Math.round(at.y)}), no menu, aimed at ${Math.round(open.x)},${Math.round(open.y)}`);
  check(sent.slice(n0).some(a => a.type === 'home_spots' && a.spots['app:notes']), 'its place is saved');
  await page.waitForTimeout(3300);
  const again = await mid('.pm-spacepage .p-app[data-app=notes]');
  check(Math.hypot(again.x - at.x, again.y - at.y) < 4, 'and it stays there after a refresh'); }
check(!(await page.locator('.pm-spacepage .p-app[data-app=notes]').evaluate(b => b.classList.contains('pm-lifted'))), 'it settles down after the drop');
await page.click('.pm-spacepage .p-app[data-app=notes] > i'); await page.waitForSelector('.p-page');
check(true, 'it still opens with a tap');
await page.click('.p-back'); await settle();
// Drop an app onto a door: it moves to that screen.
await hold('.pm-spacepage .p-app[data-app=clock]');
await page.click('.pm-send >> text=Move to a new screen'); await page.waitForTimeout(700);
await tapDoor('Home'); await page.waitForTimeout(800);
await drag('.pm-spacepage .p-app[data-app=notes]', () => mid('.pm-door:not(.pm-elsewhere) .pm-door-frame'), 'space-drag-door');
check(await page.isVisible('.pm-spacepage .p-app[data-app=notes]') && (await page.textContent('.pm-stab[data-tab=space]')) === 'Screen 2' && (await page.getAttribute('.pm-spacepage .p-app[data-app=notes]', 'data-screen')) === '1', 'dropping an app on a door moves it to that screen');
for (const app of ['notes', 'clock']) { await hold(`.pm-spacepage .p-app[data-app=${app}]`); await page.click('.pm-send >> text=Move to Home'); await page.waitForTimeout(700); }
check(!(await page.locator('.pm-door:visible').count()), 'both back Home');

// Joy uses an app: when Joy closes, the avatar walks over to it.
const askJoy = async text => {
  if (!(await page.isVisible('.p-sheet'))) { await page.click('.p-ask span'); await page.waitForSelector('.p-sheet'); await settle(); }
  await page.fill('#joy-input', text); await page.keyboard.press('Enter'); await page.waitForTimeout(900);
};
await askJoy('what is 12 times 3');
check(await page.isVisible('.p-msg.joy >> text=36'), 'Joy works it out');
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(1100);
{ let walked = false, said = '';
  for (let k = 0; k < 60 && !/Calculator/.test(said); k++) { walked = walked || await page.locator('.pm-sbot').evaluate(b => b.classList.contains('pm-walking')); said = await page.textContent('.pm-sbot .pm-say'); if (!/Calculator/.test(said)) await page.waitForTimeout(100); }
  await shot('space-walk');
  check(walked && /Calculator/.test(said), `the avatar walks over to Calculator ("${said}")`); }
await page.waitForTimeout(3500);
{ const b = await page.locator('.pm-sbot').boundingBox(); check(Math.abs(b.x + b.width / 2 - 180) < 30, 'and walks back to the middle'); }

// Talking to the space: a themed screen, going places, moving apps, worlds, avatars.
await askJoy('make me a travel screen');
await page.waitForTimeout(1200);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Travel' && await page.isVisible('.pm-spacepage .p-app[data-app=weather]'), 'Joy makes a Travel screen with Weather on it, and goes there');
check((await page.getAttribute('.p-screen', 'data-world')) === 'sunset', 'a travel screen is a sunset world');
await shot('space-travel');
await askJoy('go home'); await page.waitForTimeout(1200);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Home' && (await page.getAttribute('.p-screen', 'data-world')) === 'galaxy', '"go home" goes Home');
check(await page.isVisible('.pm-door >> text=Travel'), 'Home has a door to Travel, in its colors');
// What the space shows, printed when a check below fails (they have failed on some machines only).
const seen = async what => console.log('SPACE-DEBUG', what, JSON.stringify(sent.filter(a => a.type !== 'refresh').slice(-4)), await page.evaluate(() => JSON.stringify([(document.querySelector('.pm-stab[data-tab=space]') || {}).textContent, !!document.querySelector('.p-sheet'), [...document.querySelectorAll('.p-msg')].slice(-2).map(m => m.textContent), (document.querySelector('.p-toast') || {}).textContent, ...['calc', 'notes'].map(k => { const b = document.querySelector(`.pm-spacepage .p-app[data-app=${k}]`); return b && [k, b.dataset.screen, b.className, b.style.cssText]; })])));
await askJoy('move the calculator to my travel screen'); await page.waitForTimeout(1500);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Travel' && await page.isVisible('.pm-spacepage .p-app[data-app=calc]'), '"move the calculator to my travel screen" moves it and shows it');
if (process.exitCode) await seen('move');
await askJoy('put notes next to the calculator'); await page.waitForTimeout(1800);
{ const a = await mid('.pm-spacepage .p-app[data-app=notes]'), b = await mid('.pm-spacepage .p-app[data-app=calc]');
  check(await page.isVisible('.pm-spacepage .p-app[data-app=notes]') && Math.hypot(a.x - b.x, a.y - b.y) < 200, '"put notes next to the calculator" puts it right beside it'); }
if (process.exitCode) await seen('near');
await askJoy('make this screen neon'); await page.waitForTimeout(900);
check((await page.getAttribute('.p-screen', 'data-world')) === 'neon', '"make this screen neon" changes its world');
await shot('space-neon');
await askJoy('rename this screen to Trips'); await page.waitForTimeout(900);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Trips', 'and it can be renamed');
await askJoy('change my avatar to a fox'); await page.waitForTimeout(900);
check((await page.getAttribute('.pm-sbot svg', 'data-avatar')) === 'kit', '"change my avatar to a fox" makes Kit the fox');
await shot('space-kit');

// Hold the avatar: the studio.
{ const b = await mid('.pm-sbot svg');
  await page.mouse.move(b.x, b.y); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await page.waitForTimeout(300); }
check(await page.isVisible('.pm-studio') && !(await page.isVisible('.p-sheet')), 'holding the avatar opens the studio, not Joy');
check((await page.locator('.pm-stav').count()) === 6 && (await page.locator('.pm-stworld').count()) === 6, 'six avatars and six worlds to pick from');
await shot('space-studio');
await page.click('.pm-stav[data-avatar=pip]'); await page.waitForTimeout(700);
await page.click('.pm-stworld[data-world=ocean]'); await page.waitForTimeout(700);
await page.click('.pm-stdone'); await page.waitForTimeout(500);
check((await page.getAttribute('.pm-sbot svg', 'data-avatar')) === 'pip' && (await page.getAttribute('.p-screen', 'data-world')) === 'ocean' && !(await page.isVisible('.pm-studio')), 'picking Pip and the ocean in the studio');
await page.waitForTimeout(3300);
check((await page.getAttribute('.pm-sbot svg', 'data-avatar')) === 'pip' && (await page.textContent('.pm-stab[data-tab=space]')) === 'Trips', 'all of it stays after a refresh');
await shot('space-pip');
// Back to how it was for the rest.
for (let k = 0; k < 12; k++) {
  const name = await page.evaluate(() => { const t = document.querySelector('.pm-spacepage .p-app[data-screen="1"] > span'); return t && t.textContent; });
  if (!name) break;
  await askJoy(`move ${name} to home`); await page.waitForTimeout(900);
}
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(500);
await page.evaluate(() => window.pine.send({ type: 'screen_name', page: 1, name: '' })); await page.waitForTimeout(500);
await askJoy('go home'); await page.waitForTimeout(1000);
check(!(await page.locator('.pm-door:visible').count()), 'everything back Home');

// Build 2: the buddy and the sky.
const botHas = cls => page.locator('.pm-sbot').evaluate((b, c) => b.classList.contains(c), cls);
const svgAttr = a => page.getAttribute('.pm-sbot svg', a);
if (new Date().getMonth() === 11 && new Date().getDate() < 31) check((await svgAttr('data-hat')) === 'santa', 'in December everyone wears a Santa hat');
// Talking: the mouth opens and closes while Joy speaks.
await page.click('.p-ask span'); await page.waitForSelector('.p-sheet'); await settle();
check(await page.isVisible('.p-sheet header .pm-joyface svg'), "Joy's chat shows the avatar's face");
await page.evaluate(() => window.pineVoice.event({ type: 'speaking' }));
check(await page.locator('.p-sheet .pm-joyface .pm-open').evaluate(e => getComputedStyle(e).opacity === '1'), "the face's mouth moves while Joy talks");
await shot('space-talking');
await page.evaluate(() => window.pineVoice.event({ type: 'spoken' }));
check(!(await page.evaluate(() => document.documentElement.classList.contains('pm-joy-talking'))), 'and stops when Joy is done');
await askJoy('put on a crown'); await page.waitForTimeout(1300);
check((await svgAttr('data-hat')) === 'crown', '"put on a crown" puts a crown on');
await askJoy('wear sunglasses'); await page.waitForTimeout(1300);
check((await svgAttr('data-glasses')) === 'shades' && (await svgAttr('data-hat')) === 'crown', '"wear sunglasses" adds star shades');
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(900);
// Dress up in the studio.
{ const b = await mid('.pm-sbot svg');
  await page.mouse.move(b.x, b.y); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await page.waitForTimeout(300); }
check((await page.locator('.pm-stwear').count()) >= 12, 'the studio has hats, glasses and capes');
await page.click('.pm-stwear[data-slot=cape][data-item=gold]'); await page.waitForTimeout(600);
check((await svgAttr('data-cape')) === 'gold', 'a gold cape from the studio shows right away');
await shot('space-dressup');
await page.click('.pm-stdone'); await page.waitForTimeout(3300);
check((await svgAttr('data-cape')) === 'gold' && (await svgAttr('data-hat')) === 'crown', 'the outfit stays after a refresh');
await shot('space-outfit');
// Rub it: it giggles, and the space doesn't turn or open Joy.
{ const n0 = sent.length, c0 = await mid('.pm-spacepage .p-app[data-app=clock]'), b = await mid('.pm-sbot svg');
  await page.mouse.move(b.x - 15, b.y); await page.mouse.down();
  for (let k = 0; k < 4; k++) { await page.mouse.move(b.x + 15, b.y, { steps: 4 }); await page.mouse.move(b.x - 15, b.y, { steps: 4 }); }
  const giggled = await botHas('pm-giggle'), said = await page.textContent('.pm-sbot .pm-say');
  await page.mouse.up(); await page.waitForTimeout(500);
  const c1 = await mid('.pm-spacepage .p-app[data-app=clock]');
  check(giggled && said.length > 0 && await page.locator('.pm-sbot .pm-fly').count() >= 0, `rubbing it makes it giggle ("${said}")`);
  check(Math.abs(c0.x - c1.x) < 3 && !sent.slice(n0).some(a => a.type === 'open_joy') && !(await page.isVisible('.p-sheet')), 'rubbing neither turns the space nor opens Joy'); }
// "Dance for me": it dances.
await askJoy('dance for me'); await page.waitForTimeout(700);
{ const danced = await botHas('pm-dance'); await shot('space-dance');
  check(danced && !(await page.isVisible('.p-sheet')), '"dance for me" makes it dance'); }
// Double tap: Joy's box opens (one tap talks, when the phone can listen).
{ const n0 = sent.length, b = await mid('.pm-sbot svg');
  await page.mouse.click(b.x, b.y); await page.waitForTimeout(120); await page.mouse.click(b.x, b.y); await page.waitForTimeout(600);
  check(sent.slice(n0).filter(a => a.type === 'open_joy').length === 1 && await page.isVisible('.p-sheet'), 'a double tap opens the chat box once');
  await page.evaluate(() => window.pine.send({ type: 'back' })); }
await page.waitForTimeout(2200);
// The sky by the hour, and the weather.
check((await page.evaluate(() => window.pineSpace.debug({ hour: 13 }).sky)) === 'day' && (await page.getAttribute('.pm-spacepage', 'data-sky')) === 'day', 'midday: a day sky');
await askJoy('make it snow'); await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(1500);
check((await page.getAttribute('.pm-spacepage', 'data-weather')) === 'snow', '"make it snow" makes it snow in the space');
await shot('space-snow-day');
await page.evaluate(() => window.pineSpace.debug({ hour: 23 })); await page.waitForTimeout(600);
check((await page.getAttribute('.pm-spacepage', 'data-sky')) === 'night', 'late at night: a night sky with the moon');
await shot('space-snow-night');
await page.evaluate(() => window.pineSpace.debug({ hour: 18.5, weather: 'storm' })); await page.waitForTimeout(1200);
check((await page.getAttribute('.pm-spacepage', 'data-weather')) === 'storm', 'a storm with rain');
await shot('space-storm');
await page.evaluate(() => window.pineSpace.debug({ hour: 9, weather: 'clear' })); await page.waitForTimeout(900);
await shot('space-sunny');
await page.evaluate(() => window.pineSpace.debug({ hour: null, weather: null }));
// Tilt the phone: the space shifts a little.
{ const c0 = await mid('.pm-spacepage .p-app[data-app=clock]');
  for (let k = 0; k <= 12; k++) { await page.evaluate(g => dispatchEvent(Object.assign(new Event('deviceorientation'), { alpha: 0, beta: 40, gamma: g })), k === 0 ? 0 : 22); await page.waitForTimeout(40); }
  await page.waitForTimeout(200);
  const c1 = await mid('.pm-spacepage .p-app[data-app=clock]');
  check(Math.hypot(c1.x - c0.x, c1.y - c0.y) > 4, `tilting the phone shifts the view (${Math.round(Math.hypot(c1.x - c0.x, c1.y - c0.y))}px)`);
  for (let k = 0; k < 40; k++) await page.evaluate(() => dispatchEvent(Object.assign(new Event('deviceorientation'), { alpha: 0, beta: 40, gamma: 0 }))); }
// Shake to tidy: a dragged app goes back on its ring, gliding.
{ const k = await page.getAttribute('.pm-spacepage .p-app[data-app=clock]', 'data-key');
  await page.evaluate(key => window.pine.send({ type: 'home_spots', spots: { [key]: [3.3, -2.9] } }), k); await page.waitForTimeout(800);
  const n0 = sent.length;
  for (let n = 0; n < 4; n++) { await page.evaluate(m => dispatchEvent(Object.assign(new Event('devicemotion'), { accelerationIncludingGravity: { x: m, y: 9.8, z: 0 } })), n % 2 ? 24 : -24); await page.waitForTimeout(160); }
  await page.waitForTimeout(300);
  const said = await page.textContent('.pm-sbot .pm-say');
  check(sent.slice(n0).some(a => a.type === 'home_tidy' && a.page === 0) && /tidy/i.test(said), 'shaking the phone tidies the screen');
  await page.waitForTimeout(1200);
  check(!(await page.evaluate(() => JSON.parse(document.querySelector('#pm-home').dataset.layout).spots || {}))[k], 'and the dragged place is forgotten'); }

// Build 3: Joy runs your day.
const notes = items => writeFileSync(notesFile, JSON.stringify({ enabled: true, items: items.map((p, i) => ({ key: 'k' + i, app: 'Chat', title: 'x', text: 'y', package: p })) }));
const refresh = () => page.evaluate(() => window.pine.send({ type: 'refresh' }));
await page.evaluate(() => window.pineSpace.debug({ hour: 14, weather: 'clear' }));
await refresh(); await page.waitForTimeout(600);
notes(['com.example.chat']); await refresh();
check(await page.waitForSelector('.pm-plane', { state: 'attached', timeout: 6000 }).then(() => true, () => false), 'news flies in as a paper plane');
await page.waitForTimeout(250); await shot('space-plane');
// Its words are only there for a moment, so watch for them.
check(await page.waitForFunction(() => /news/i.test(document.querySelector('.pm-sbot .pm-say')?.textContent || ''), null, { timeout: 6000 }).then(() => true, () => false), 'news for an app not on the screen lands on the character');
await page.evaluate(() => window.pineSpace.plane('app:clock'));
{ let landed = false; for (let k = 0; k < 25 && !landed; k++) { await page.waitForTimeout(100); landed = await page.locator('.pm-spacepage .p-app[data-app=clock]').evaluate(b => b.classList.contains('pm-landed')); }
  check(landed, 'a plane for an app on the screen lands on that app'); }
// Focus: the space goes calm, news waits, and comes when focus ends.
await askJoy('focus for 25 minutes'); await page.waitForTimeout(1500);
check(await page.locator('.pm-spacepage').evaluate(p => p.classList.contains('pm-focus')) && /25 min/.test(await page.textContent('.pm-ftime b')), '"focus for 25 minutes" makes a focus bubble with a timer');
await shot('space-focus');
notes(['com.example.chat', 'com.example.mail']); await refresh(); await page.waitForTimeout(700);
check(!(await page.locator('.pm-plane').count()), 'news waits while focusing');
await page.click('.pm-ftime em'); await page.waitForTimeout(600);
check(!(await page.locator('.pm-spacepage').evaluate(p => p.classList.contains('pm-focus'))) && /1 app sent news/.test(await page.textContent('.pm-sbot .pm-say')) && !(await page.isVisible('.p-sheet')), 'End finishes focus and says what came in');
check((await page.waitForSelector('.pm-plane', { timeout: 2500 }).catch(() => null)) !== null, 'and the waiting news flies in');
notes([]); await page.waitForTimeout(2500); await refresh();
// Drop an app on the character: it helps with it.
{ const n0 = sent.length;
  await drag('.pm-spacepage .p-app[data-app=weather]', () => mid('.pm-sbot svg'), 'space-catch');
  await page.waitForTimeout(1500);
  check(sent.slice(n0).some(a => a.type === 'ask' && a.quiet && /weather/i.test(a.text)) && !(await page.isVisible('.p-sheet')), 'dropping Weather on the character asks Joy about the weather');
  check((await page.textContent('.pm-sbot .pm-say')).length > 5, `and it answers in its bubble ("${(await page.textContent('.pm-sbot .pm-say')).slice(0, 40)}")`); }
// Drop an app on another app: they make a group.
{ const n0 = sent.length;
  await drag('.pm-spacepage .p-app[data-app=clock]', () => mid('.pm-spacepage .p-app[data-app=calc] > i'), 'space-join');
  await page.waitForTimeout(800);
  const joined = sent.slice(n0).filter(a => a.type !== 'refresh');
  check(joined.some(a => a.type === 'home_join' && a.key === 'app:clock' && a.onto === 'app:calc') && await page.isVisible('.pm-spacepage .pm-group[data-group=Tools]'), 'dropping Clock on Calculator makes a Tools group' + (joined.some(a => a.type === 'home_join') ? '' : ' ' + JSON.stringify(joined).slice(0, 200)));
  await shot('space-group');
  for (const k of ['app:clock', 'app:calc']) await page.evaluate(key => window.pine.send({ type: 'home_ungroup', key }), k);
  await page.waitForTimeout(600); }
// The morning show.
await page.evaluate(() => window.pineSpace.debug({ hour: 8, weather: 'clear' }));
await page.evaluate(() => window.pineSpace.morning());
await page.waitForTimeout(400);
check(/morning/i.test(await page.textContent('.pm-sbot .pm-say')), 'the morning show starts with good morning');
await shot('space-morning');
{ let bye = false; for (let k = 0; k < 40 && !bye; k++) { await page.waitForTimeout(500); bye = /wonderful day/.test(await page.textContent('.pm-sbot .pm-say')); }
  check(bye, 'it walks through the day and signs off'); }
await page.evaluate(() => window.pineSpace.debug({ hour: null, weather: null }));

// Build 4: friends and memories.
const jpeg = (a, b) => page.evaluate(([a, b]) => { const c = document.createElement('canvas'); c.width = 900; c.height = 600; const g = c.getContext('2d'); const gr = g.createLinearGradient(0, 0, 900, 600); gr.addColorStop(0, a); gr.addColorStop(1, b); g.fillStyle = gr; g.fillRect(0, 0, 900, 600); g.fillStyle = '#fff'; g.beginPath(); g.arc(450, 300, 140, 0, 7); g.fill(); return c.toDataURL('image/jpeg', 0.9).split(',')[1]; }, [a, b]);
{ const b = await mid('.pm-sbot svg');
  await page.mouse.move(b.x, b.y); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await page.waitForTimeout(300); }
check(await page.isVisible('.pm-stplant') && await page.isVisible('.pm-stpost') && await page.isVisible('.pm-stinvite'), 'the studio has Plant photos, Make a postcard and Invite a friend');
{ const chooser = page.waitForEvent('filechooser');
  await page.click('.pm-stplant');
  const fc = await chooser;
  await fc.setFiles([{ name: 'beach.jpg', mimeType: 'image/jpeg', buffer: Buffer.from(await jpeg('#ff9a5c', '#3ec8ff'), 'base64') }, { name: 'park.jpg', mimeType: 'image/jpeg', buffer: Buffer.from(await jpeg('#8be36a', '#ffd25e'), 'base64') }]); }
await page.waitForTimeout(2500);
check(sent.some(a => a.type === 'garden_add' && a.b64.length === 2) && (await page.locator('.pm-photo').count()) === 2, 'planting two photos puts them in the Memory Garden');
{ let loaded = false; for (let k = 0; k < 30 && !loaded; k++) { await page.waitForTimeout(100); loaded = await page.locator('.pm-photo img').first().evaluate(i => i.src.startsWith('data:image/jpeg') && i.naturalWidth > 0); }
  check(loaded, 'the photos show in little frames, floating around Home'); }
await page.waitForTimeout(3000);
await shot('space-garden');
check((await page.locator('.pm-photo').count()) === 2, 'and stay after a refresh');
// Turned any way, the photos stay above the ask bar, where they can be tapped.
{ let low = 0; const bar = await page.locator('.p-ask-row').evaluate(e => e.getBoundingClientRect().top);
  for (let k = 0; k < 8; k++) {
    await page.mouse.move(250, 560); await page.mouse.down(); await page.mouse.move(130, 560, { steps: 6 }); await page.waitForTimeout(120); await page.mouse.up(); await page.waitForTimeout(900);
    low = Math.max(low, ...(await page.locator('.pm-photo').evaluateAll(l => l.map(e => { const r = e.getBoundingClientRect(); return r.top + r.height / 2; }))));
  }
  check(low < bar, `turned any way, the photos stay above the ask bar (${Math.round(low)} of ${Math.round(bar)})`); }
// A photo, big; then a postcard with it.
await page.locator('.pm-photo:visible').first().click({ force: true }); await page.waitForTimeout(500);
check(await page.isVisible('.pm-lightbox img') && /Planted/.test(await page.textContent('.pm-lightbox p')), 'tapping a photo shows it big, with when it was planted');
await shot('space-lightbox');
await page.click('.pm-lbpost'); await page.waitForTimeout(1500);
check(await page.isVisible('.pm-postcard canvas') && (await page.evaluate(() => (window.pineSpace.lastPostcard || '').length)) > 50000, 'Make a postcard draws one, with the photo and the character');
await page.fill('#pm-pctext', 'Wish you were here!'); await page.waitForTimeout(900);
await shot('space-postcard');
await page.click('.pm-pcshare'); await page.waitForTimeout(600);
check(!!(await page.evaluate(() => window.pineSpace.sentPostcard)) && !(await page.isVisible('.pm-postcard')) && /on its way/.test(await page.textContent('.pm-sbot .pm-say')), 'Send it sends the postcard');
// Take a photo out.
await page.locator('.pm-photo:visible').first().click({ force: true }); await page.waitForTimeout(400);
await page.click('.pm-lbremove'); await page.waitForTimeout(3600);
check(sent.some(a => a.type === 'garden_remove') && (await page.locator('.pm-photo').count()) === 1, 'Remove takes a photo out of the garden');
await askJoy('make a postcard'); await page.waitForTimeout(1500);
check(await page.isVisible('.pm-postcard canvas'), '"make a postcard" opens the postcard maker');
await page.click('.pm-postcard .pm-lbclose');
// Invite a friend, and visit them (here: a link made the same way, for "Sam").
const link = await page.evaluate(() => window.pineSpace.invite('Sam', 'Welcome to Sam\'s place!'));
check(link.startsWith('joyspace-') && sent.some(a => a.type === 'space_share' && a.link === link), 'Invite a friend makes a joyspace link to share');
// Sam's space: a fox in a neon world.
const sams = await page.evaluate(l => { const b = atob(l.slice(9).replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((l.length - 9 + 3) % 4)); const v = JSON.parse(decodeURIComponent(escape(b))); v.a = 'kit'; v.t = 'neon'; v.o = { hat: 'crown' }; return 'joyspace-' + btoa(unescape(encodeURIComponent(JSON.stringify(v)))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); }, link);
await askJoy('Come visit my Joy Space! ' + sams); await page.waitForTimeout(1500);
check(await page.isVisible('.pm-visitbar >> text=Sam') && (await page.getAttribute('.pm-host svg', 'data-avatar')) === 'kit' && (await page.getAttribute('.p-screen', 'data-world')) === 'neon', "a joyspace link takes you to Sam's space: Sam's fox, Sam's world");
check((await page.locator('.pm-visit-app').count()) >= 5 && await page.isVisible('.pm-sbot:not(.pm-host)'), 'with their apps, and your own character comes along');
await page.waitForTimeout(1200);
await shot('space-visit');
{ const at = await page.evaluate(() => { const bots = [...document.querySelectorAll('.pm-sbot')].map(b => b.getBoundingClientRect()); const apps = [...document.querySelectorAll('.pm-visit-app')].filter(a => a.style.visibility !== 'hidden').map(a => { const r = a.querySelector('i').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; }).filter(p => p.y > 200 && p.y < 640 && bots.every(r => p.x < r.left - 10 || p.x > r.right + 10 || p.y < r.top - 10 || p.y > r.bottom + 10)); return apps[0]; });
  await page.mouse.click(at.x, at.y); await page.waitForTimeout(300); }
check(/my /.test(await page.textContent('.pm-host .pm-say')), "tapping Sam's app: Sam's character says so");
await page.waitForTimeout(3300);
check(await page.isVisible('.pm-visitbar'), 'the visit stays through a refresh');
await page.click('.pm-visithome'); await page.waitForTimeout(800);
check(!(await page.isVisible('.pm-visitbar')) && !(await page.locator('.pm-host').count()) && (await page.locator('.pm-photo').count()) === 1, 'Go home comes back to your own space');

// Web apps keep their brand: WhatsApp's own logo, kept in the app, so it shows offline too.
check(await page.evaluate(() => { const b = [...document.querySelectorAll('.pm-spacepage .p-app.web')].find(b => /WhatsApp/.test(b.textContent)); const i = b && b.querySelector('i'); return !!i && i.classList.contains('has') && getComputedStyle(i).backgroundImage.startsWith('url("data:image/svg+xml'); }), "WhatsApp shows its own logo when the phone doesn't have the app");
// Any web app keeps its brand: the phone reads the logo the site's own page names
// (here only in the page's <link rel=icon>: no /apple-touch-icon.png, no /favicon.ico).
{ const http = await import('node:http');
  const site = http.createServer((q, r) => {
    if (q.url.startsWith('/app')) { r.writeHead(200, { 'content-type': 'text/html' }); return r.end('<!doctype html><html><head><title>Brand</title><link rel="icon" sizes="192x192" href="../img/brand-192.png"><link rel="stylesheet" href="x.css"></head><body>hi</body></html>'); }
    if (q.url === '/img/brand-192.png') { r.writeHead(200, { 'content-type': 'image/png' }); return r.end(greenPng); }
    r.writeHead(404); r.end();
  });
  await new Promise(ok => site.listen(0, '127.0.0.1', ok));
  const at = `http://127.0.0.1:${site.address().port}/app/`;
  await page.evaluate(u => window.pine.send({ type: 'app_call', method: 'store.add', args: { name: 'Brandy', url: u } }), at);
  await page.waitForTimeout(800);
  await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(600);
  let st = null;
  for (let k = 0; k < 30 && !(st && st.has); k++) { await page.waitForTimeout(300); st = await page.evaluate(() => { const x = [...document.querySelectorAll('i[data-site*="127.0.0.1"]')][0]; return x ? { has: x.classList.contains('has'), bg: getComputedStyle(x).backgroundImage.slice(0, 30) } : null; }); }
  check(st && st.has && st.bg.startsWith('url("data:image/png'), `an app you add keeps its logo, found on its own page (${st && st.bg})`);
  // The Joy Store shows each app's logo too.
  await page.evaluate(() => window.pine.send({ type: 'open', app: 'store' })); await page.waitForTimeout(900);
  let ok2 = false;
  for (let k = 0; k < 20 && !ok2; k++) { await page.waitForTimeout(200); ok2 = await page.evaluate(() => [...document.querySelectorAll('.a-store-card')].some(c => /Brandy/.test(c.textContent) && c.querySelector('i.has')) && [...document.querySelectorAll('.a-store-card')].some(c => /WhatsApp/.test(c.textContent) && c.querySelector('i.has'))); }
  check(ok2, 'the Joy Store shows each app with its logo');
  await shot('store-logos');
  await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'store.remove', args: { id: 'brandy' } })); await page.waitForTimeout(500);
  await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(800);
  site.close(); }
// Telegram and WhatsApp show their own icons when the phone has them installed.
await page.evaluate(() => { const c = document.createElement('canvas'); c.width = c.height = 96; const g = c.getContext('2d'); g.fillStyle = '#29a9eb'; g.beginPath(); g.arc(48, 48, 46, 0, 7); g.fill(); const url = c.toDataURL(); window.PineAndroid = { post: j => window.pineTestSend(j), icon: p => p === 'org.telegram.messenger' ? url : '' }; });
// A redraw (a quiet refresh that changes nothing leaves the page alone).
await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(800);
{ const tg = page.locator('.pm-spacepage .p-app.web i').filter({ hasText: 'T' }).first();
  let st = null;
  for (let k = 0; k < 20 && !(st && st.bg.startsWith('url("data')); k++) { if (k) await page.waitForTimeout(150); st = await page.evaluate(() => { const all = [...document.querySelectorAll('.pm-spacepage .p-app.web')].filter(b => /Telegram/.test(b.textContent)); const x = all.length && all[0].querySelector('i'); return x ? { n: all.length, has: x.classList.contains('has'), inline: x.style.backgroundImage.slice(0, 20), bg: getComputedStyle(x).backgroundImage.slice(0, 30) } : null; }); }
  if (!(st && st.bg.startsWith('url("data'))) console.log('ICON-DEBUG', JSON.stringify(st));
  check(st && st.has && st.bg.startsWith('url("data:image/png'), `Telegram shows its own icon in Joy Space (${st && st.bg})`); }
await page.evaluate(() => { const b = [...document.querySelectorAll('.pm-spacepage .p-app.web')].find(b => /Telegram/.test(b.textContent)); if (b) window.pineSpace.face(b.dataset.key); });
await page.waitForTimeout(600); await shot('space-store-icons');
await page.evaluate(() => { delete window.PineAndroid; });

// Pinch-ish zoom (wheel stands in for the pinch in the test browser).
const size = () => page.locator('.pm-spacepage .p-app[data-app=clock]').evaluate(b => b.getBoundingClientRect().width);
const small = await size();
await page.mouse.move(180, 400); for (let n = 0; n < 5; n++) await page.mouse.wheel(0, -100); await page.waitForTimeout(400);
check(await size() > small * 1.1, 'zooming in brings the apps closer');
await shot('space-zoom');

// Joy Space is the default; the + menu switches to the regular screens and back.
check(await page.locator('.pm-spacepage').count() === 1, 'Joy Space is the home screen by default');
await page.locator('.pm-dotadd').first().click(); await page.waitForTimeout(300);
await page.locator('.pm-edit .pm-edit-style').click(); await page.waitForTimeout(900);
check(await page.locator('.pm-spacepage').count() === 0 && await page.locator('.pm-page .p-app').count() > 3, 'the + menu switches to the regular screen');
await shot('regular-screen');
await page.locator('.pm-dotadd').first().click(); await page.waitForTimeout(300);
check(/Use Joy Space/.test(await page.locator('.pm-edit .pm-edit-style').textContent()), 'the regular screen offers Joy Space back');
await page.locator('.pm-edit .pm-edit-style').click(); await page.waitForTimeout(900);
check(await page.locator('.pm-spacepage').count() === 1, 'and Joy Space comes back');

// The same switch as a button in plain sight on both screens.
check(/Regular screen/.test(await page.locator('.pm-sswitch').textContent()) && await page.locator('.pm-sswitch').isVisible(), 'Joy Space shows a Regular screen button');
await page.locator('.pm-sswitch').click(); await page.waitForTimeout(900);
check(await page.locator('.pm-spacepage').count() === 0 && await page.locator('.pm-backspace').isVisible(), 'it switches, and the regular screen shows a Joy Space button');
await shot('regular-screen-button');
await page.locator('.pm-backspace').click(); await page.waitForTimeout(900);
check(await page.locator('.pm-spacepage').count() === 1, 'which brings Joy Space back');
await shot('space-switch-button');

await browser.close(); proc.kill();
