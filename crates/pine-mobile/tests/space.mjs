// Drives the Joy Space home screen (space.js). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/space.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-space-'));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_FILES: join(data, 'Files') } });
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
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
// PINE_TEXT=1.5 stands in for a phone with large text (Terry's is at 1.5): tile names grow.
if (process.env.PINE_TEXT) await page.addStyleTag({ content: `.pm-spacepage .p-app.pm-st>span{font-size:${12.5 * process.env.PINE_TEXT}px!important}.pm-spacepage .pm-sub{font-size:${9.5 * process.env.PINE_TEXT}px!important}` });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const settle = () => page.waitForTimeout(400);
await settle();

check(await page.isVisible('.pm-spacepage'), 'home is Joy Space');
check(await page.isVisible('.pm-sbot'), 'ATOM is in the middle');
const tiles = await page.locator('.pm-spacepage .p-app').count();
check(tiles >= 10, `the apps float in the space (${tiles})`);
check(await page.isVisible('.pm-shead >> text=Joy Space'), 'the bar says Joy Space');
check((await page.textContent('.p-ask span')).includes('A.T.O.M.'), 'ask bar asks Joy or A.T.O.M.');
await shot('space-home');

// Drag to look: tiles move, nothing opens.
const before = await page.locator('.pm-spacepage .p-app[data-app=clock]').boundingBox();
const sentBefore = sent.length;
await page.mouse.move(250, 420); await page.mouse.down(); await page.mouse.move(150, 430, { steps: 8 }); await page.mouse.up();
await page.waitForTimeout(700);
const after = await page.locator('.pm-spacepage .p-app[data-app=clock]').boundingBox();
check(Math.abs(before.x - after.x) > 20, 'dragging turns the space');
check(sent.slice(sentBefore).every(a => a.type === 'refresh'), 'a drag opens nothing');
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
const hold = async sel => {
  await page.evaluate(s => { const b = document.querySelector(s); if (b && b.dataset.key) window.pineSpace.face(b.dataset.key); }, sel); await page.waitForTimeout(450);
  const bx = await page.locator(sel + ' > i').boundingBox();
  await page.mouse.move(bx.x + bx.width / 2, bx.y + bx.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await settle();
};
await hold('.pm-spacepage .p-app[data-app=calc]');
await page.click('.pm-send >> text=Remove from home screen'); await settle();
check(!(await page.locator('.pm-spacepage .p-app[data-app=calc]').count()) && await page.isVisible('.p-toast >> text=still in All apps'), 'Calculator comes off the home screen');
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
  let at = null;
  for (let k = 0; k < 20 && !at; k++) {
    at = await page.evaluate(n => { const d = [...document.querySelectorAll('.pm-door:not(.pm-elsewhere)')].find(d => d.querySelector('b').textContent === n); if (!d) return null; const r = d.getBoundingClientRect(); return r.width ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null; }, name);
    if (!at) await page.waitForTimeout(100);
  }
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
  await page.evaluate(s => { const b = document.querySelector(s); if (b && b.dataset.key) window.pineSpace.face(b.dataset.key); }, sel); await page.waitForTimeout(450);
  const from = await mid(sel + ' > i');
  if (typeof to === 'function') to = await to();
  await page.mouse.move(from.x, from.y); await page.mouse.down(); await page.waitForTimeout(750);
  const lifted = await page.locator(sel).evaluate(b => b.classList.contains('pm-lifted'));
  for (let k = 1; k <= 12; k++) { await page.mouse.move(from.x + (to.x - from.x) * k / 12, from.y + (to.y - from.y) * k / 12); await page.waitForTimeout(16); }
  if (shotName) await shot(shotName);
  await page.mouse.up(); await page.waitForTimeout(900);
  return lifted;
};
const n0 = sent.length;
check(await drag('.pm-spacepage .p-app[data-app=notes]', { x: 110, y: 500 }, 'space-drag'), 'holding an app lifts it');
{ const at = await mid('.pm-spacepage .p-app[data-app=notes]');
  check(Math.hypot(at.x - 110, at.y - 500) < 60 && !(await page.isVisible('.pm-msheet')), `it lands where it is dropped (${Math.round(at.x)},${Math.round(at.y)}), no menu`);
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
await askJoy('move the calculator to my travel screen'); await page.waitForTimeout(1500);
check((await page.textContent('.pm-stab[data-tab=space]')) === 'Travel' && await page.isVisible('.pm-spacepage .p-app[data-app=calc]'), '"move the calculator to my travel screen" moves it and shows it');
await askJoy('put notes next to the calculator'); await page.waitForTimeout(1800);
{ const a = await mid('.pm-spacepage .p-app[data-app=notes]'), b = await mid('.pm-spacepage .p-app[data-app=calc]');
  check(await page.isVisible('.pm-spacepage .p-app[data-app=notes]') && Math.hypot(a.x - b.x, a.y - b.y) < 200, '"put notes next to the calculator" puts it right beside it'); }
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

// Pinch-ish zoom (wheel stands in for the pinch in the test browser).
const size = () => page.locator('.pm-spacepage .p-app[data-app=clock]').evaluate(b => b.getBoundingClientRect().width);
const small = await size();
await page.mouse.move(180, 400); for (let n = 0; n < 5; n++) await page.mouse.wheel(0, -100); await page.waitForTimeout(400);
check(await size() > small * 1.1, 'zooming in brings the apps closer');
await shot('space-zoom');

await browser.close(); proc.kill();
