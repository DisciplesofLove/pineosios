// Joy comes along (along.js): the character in every app, what it reacts to, the colors of your world,
// that the small print stays readable in each, and that nothing keeps moving on an app left alone.
//   node crates/pine-mobile/tests/along.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-along-'));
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
if (big > 1) await page.addStyleTag({ content: `.p-page{zoom:${big}}` });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const wait = ms => page.waitForTimeout(ms * slow);
const until = async (fn, arg, ms = 8000) => { try { await page.waitForFunction(fn, arg, { timeout: ms * slow }); return true; } catch (_) { return false; } };
const shot = name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const has = sel => page.evaluate(s => !!document.querySelector(s), sel);
const text = sel => page.evaluate(s => (document.querySelector(s) || {}).textContent || '', sel);
const send = async (a, sel) => { await page.evaluate(a => window.pine.send(a), a); if (sel) await until(s => document.querySelector(s), sel); await wait(250); };
const title = t => until(t => (document.querySelector('.p-page-top h2') || {}).textContent === t, t);
const open = async (app, t) => { await send({ type: 'home' }); await send({ type: 'open', app }); await title(t); await wait(150); };
const said = re => until(re => { const e = document.querySelector('.pm-along.pm-alsaying .pm-alsay'); return e && new RegExp(re).test(e.textContent); }, re);
const alone = () => page.evaluate(() => document.querySelectorAll('.pm-along').length);
await page.evaluate(() => window.pineSpace.debug({ hour: 21, calm: false })); await wait(1000);
check(!(await has('.pm-along')), 'the home screen has only its own character');

// In an app: at the top right, clear of the title, the status bar and the page.
await open('calc', 'Calculator');
check(await has('.p-page-top .pm-along svg') && await alone() === 1, 'the character came along into the calculator');
check(await said('Math time'), 'it says hello the first time that day');
const fits = () => page.evaluate(() => {
  const r = s => document.querySelector(s).getBoundingClientRect(), a = r('.pm-along svg'), h = document.createRange(), t = document.querySelector('.p-page-top h2'); h.selectNodeContents(t);
  const s = r('.p-page .p-status'), b = r('.p-page-body'), k = document.querySelector('.p-page-body').firstElementChild.getBoundingClientRect(), clip = r('.pm-albody');
  return { title: h.getBoundingClientRect().right <= r('.pm-along').left, page: clip.bottom <= k.top + 1, edge: a.right <= innerWidth, wide: document.documentElement.scrollWidth <= innerWidth };
});
for (const [k, v] of Object.entries(await fits())) check(v, `it is not in the way (${k})`);
await shot('along-calc');
const key = k => page.click(`.a-key:text-is("${k}")`).then(() => wait(120));
for (const k of ['6', '×', '7', '=']) await key(k);
check(await said('big answer'), '6 × 7 gets a special cheer');
await key('AC'); for (const k of ['5', '÷', '0', '=']) await key(k);
check(await said('try again'), 'a sum that cannot be done: "try again?"');
await open('calc', 'Calculator'); await wait(700);
check(!(await has('.pm-alsaying')), 'the hello comes once a day, not every time');

// It looks where you touch.
await page.mouse.move(40, 700); await page.mouse.down(); await page.mouse.up(); await wait(60);
check(await page.evaluate(() => /translate\(-/.test(document.querySelector('.pm-along .pm-pupils').style.transform)), 'its eyes go to where you touch');

// An empty page: the whole character sits there.
await open('notes', 'Notes');
check(await has('.a-empty .pm-along.pm-albig') && await alone() === 1, 'on an empty page it sits in the middle, and only there');
check(await page.evaluate(() => getComputedStyle(document.querySelector('.a-empty > i')).display === 'none'), 'in place of the grey picture');
await wait(500); await shot('along-notes');
await send({ type: 'app_call', method: 'notes.new', args: {} });
check(await has('.p-page-top .pm-along') && await alone() === 1, 'writing a note, it is back at the top');
await send({ type: 'app_call', method: 'notes.save', args: { title: 'Eggs', body: 'and milk' } });
check(await said('Saved'), 'a saved note gets a hop and "Saved!"');

// Left alone it falls asleep, and nothing on the page moves any more.
await open('clock', 'Clock'); await wait(2800);
await page.evaluate(() => pineAlong.doze()); await wait(100);
check(await page.evaluate(() => document.querySelector('.p-page').getAnimations({ subtree: true }).filter(a => a.playState === 'running').length === 0), 'asleep: nothing on the page is moving');
await page.mouse.click(190, 790); await wait(60);
check(!(await has('.pm-aldoze')), 'a touch wakes it');
check(await page.evaluate(() => document.querySelector('.p-page').getAnimations({ subtree: true }).every(a => a.effect.getComputedTiming().iterations < 50)), 'awake, nothing loops for ever');

// A tap on it opens Joy (or listens, where there is a microphone).
await page.click('.pm-along'); await until(() => document.querySelector('.p-sheet'));
check(await has('.p-sheet') && await alone() === 0, 'a tap opens Joy, and the character is in her box');
await send({ type: 'back' }); await wait(300);

// The colors of your world, and the grey small print still readable on them.
const seen = new Set();
for (const w of ['galaxy', 'ocean', 'forest', 'sunset', 'neon', 'candy']) {
  await send({ type: 'home' }); await send({ type: 'screen_theme', page: 0, theme: w }); await send({ type: 'open', app: 'settings' }); await title('Settings'); await wait(200);
  const c = await page.evaluate(() => {
    const p = document.querySelector('.p-page'), cs = getComputedStyle(p), v = n => cs.getPropertyValue(n).trim(), rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
    const lum = c => { const [r, g, b] = c.map(x => { x /= 255; return x <= .03928 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4; }); return .2126 * r + .7152 * g + .0722 * b; };
    const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + .05) / (y + .05); };
    // The lightest the background gets: the top of the sky under the full light.
    const sky = rgb(v('--w-sky0')), glow = v('--w-glow0').split(' ').map(Number), top = sky.map((s, i) => s + (glow[i] - s) * .18);
    return { sky: v('--w-sky0'), bg: cs.backgroundImage.includes('linear-gradient'), small: ratio(rgb(v('--j-ink-3')), top), button: Math.min(...v('--j-grad').match(/#\w{6}/g).map(h => ratio([255, 255, 255], rgb(h)))) };
  });
  seen.add(c.sky);
  check(c.bg && c.small >= 4.5, `${w}: small print stands out (${c.small.toFixed(1)} to 1)`);
  check(c.button >= 3.8, `${w}: so do the words on buttons (${c.button.toFixed(1)} to 1)`);
  await shot('along-' + w);
}
check(seen.size === 6, 'each world gives the apps its own colors');

// Who you picked and what they wear.
await send({ type: 'home' }); await send({ type: 'set_avatar', name: 'kit' }); await send({ type: 'open', app: 'clock' }); await title('Clock');
const who = await page.evaluate(() => [document.querySelector('.pm-along').dataset.avatar, pineSpace.me().avatar]);
check(who[0] === 'kit' && who[1] === 'kit', `it is the character from the home screen (${who[0]})`);

// Calm mode: there, but still and quiet.
await page.evaluate(() => { pineSpace.debug({ calm: true }); });
await open('calendar', 'Calendar'); await wait(700);
check(await has('.pm-along') && !(await has('.pm-alsaying, .pm-alup, .pm-alwave')), 'Calm mode: it sits still and says nothing');
await page.evaluate(() => pineSpace.debug({ calm: false }));

// Switched off in the studio.
await send({ type: 'home' }); await page.evaluate(() => pineSpace.studio()); await wait(300);
await page.evaluate(() => document.querySelector('#pm-stalong').click()); await page.evaluate(() => document.querySelector('.pm-stdone').click());
await open('calc', 'Calculator');
check(!(await has('.pm-along')), 'switched off, it stays home');
await browser.close(); proc.kill();
