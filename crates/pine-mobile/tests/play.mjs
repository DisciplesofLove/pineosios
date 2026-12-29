// Play with Joy (play.js): the Play button, three games, party tricks, asking for them, New Year's
// countdown and fireworks, and Android's Home and Back closing whatever sits over the home screen.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/play.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-play-'));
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
if (big > 1) await page.addStyleTag({ content: `.pm-play{zoom:${big}}` });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const wait = ms => page.waitForTimeout(ms * slow);
const until = async (fn, arg, ms = 8000) => { try { await page.waitForFunction(fn, arg, { timeout: ms * slow }); return true; } catch (_) { return false; } };
const shot = name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const has = sel => page.evaluate(s => !!document.querySelector(s), sel);
const text = sel => page.evaluate(s => (document.querySelector(s) || {}).textContent || '', sel);
const ask = async t => { await page.evaluate(t => window.pine.send({ type: 'ask', text: t, here: 0, quiet: true }), t); };
await page.evaluate(() => window.pineSpace.debug({ hour: 21 })); await wait(1200);

// The menu, from the button on the home screen.
await shot('play-home');
check(await page.isVisible('.pm-shead .pm-plopen'), 'Joy Space has a Play button');
await page.click('.pm-shead .pm-plopen'); await until(() => document.querySelector('.pm-plmenu'));
check((await page.locator('.pm-plgame').count()) === 3, 'three games to choose from');
await wait(300); await shot('play-menu');
check(await page.evaluate(() => { const s = document.querySelector('.pm-plstage'); return s.scrollWidth <= s.clientWidth + 1; }), 'nothing runs off the side');
for (const [id, re] of [['joke', /[?.] /], ['coin', /Heads|Tails/], ['dice', /makes \d+/]]) { await page.click(`[data-trick=${id}]`); check(re.test(await text('.pm-plsay')), `${id}: ${await text('.pm-plsay')}`); }
check(!(await page.isChecked('#pm-plsound')), 'sounds are off until turned on');

// Star Catch: follows the finger, ends by itself, keeps a best score, plays again.
await page.click('[data-game=stars]'); await until(() => document.querySelector('.pm-plcatcher'));
const at = () => page.evaluate(() => document.querySelector('.pm-plcatcher').getBoundingClientRect().left);
await page.mouse.move(60, 700); await page.mouse.down(); await wait(500); const l = await at(); await page.mouse.move(330, 700); await wait(500); const r = await at(); await page.mouse.up();
check(r - l > 150, `the character follows the finger (${Math.round(l)} to ${Math.round(r)})`);
await wait(900); await shot('play-stars');
await page.evaluate(() => { localStorage.removeItem('pm-best-stars'); }).catch(() => {});
await page.evaluate(() => window.pinePlay.debug({ stars: 2 }));
check(await until(() => document.querySelector('.pm-plover')), 'the game ends when the time is up');
check(/You caught \d+ point/.test(await text('.pm-plover')), await text('.pm-plover p'));
await page.click('.pm-plagain'); check(!(await has('.pm-plover')), 'Play again starts a new one');

// Rock Paper Scissors.
await page.click('.pm-plback'); await page.click('[data-game=rps]');
for (let k = 0; k < 3; k++) { await page.click('.pm-plhand >> nth=' + k); await until(() => /too!|win|got me|nice one|Gotcha|My point/.test(document.querySelector('.pm-plsay').textContent)); await page.waitForTimeout(60); }
check(/too!|win|got me|nice one|Gotcha/.test(await text('.pm-plsay')) && /Run: \d/.test(await text('.pm-plscore')), `rock paper scissors: ${await text('.pm-plsay')}`);
await shot('play-rps');

// Copy Joy: repeat it right for two rounds, then get one wrong.
await page.click('.pm-plback'); await page.click('[data-game=copy]');
for (let round = 1; round <= 2; round++) {
  await until(n => document.querySelector('.pm-plscore').textContent === 'Round ' + n && document.querySelector('.pm-plsay').textContent === 'Your turn!', round);
  const seq = await page.getAttribute('.pm-plpads', 'data-seq'); if (round === 2) await shot('play-copy');
  for (const n of seq) await page.click('.pm-plpad >> nth=' + n);
}
await until(() => document.querySelector('.pm-plscore').textContent === 'Round 3' && document.querySelector('.pm-plsay').textContent === 'Your turn!');
const seq = await page.getAttribute('.pm-plpads', 'data-seq'); await page.click('.pm-plpad >> nth=' + ((+seq[0] + 1) % 4));
await until(() => document.querySelector('.pm-plover')); check(/You copied 2 in a row/.test(await text('.pm-plover')), 'Copy Joy counts what you copied');
await shot('play-over');

// Android's Back and Home close what is over the home screen.
await page.evaluate(() => window.pine.back()); await wait(300); check(!(await has('.pm-play')), 'Back closes the game');
await wait(2500);
const over = async (what, open, sel) => { for (const way of ['back', 'home']) { await page.evaluate(open); await wait(300); const was = await has(sel); await page.evaluate(w => window.pine[w](), way); await wait(400); check(was && !(await has(sel)), `${way === 'back' ? 'Back' : 'Home'} closes ${what}`); } };
await over('the + menu', () => document.querySelector('.pm-shead .pm-dotadd').click(), '.pm-msheet');
await over('Dress up', () => window.pineSpace.studio(), '.pm-studio');

// Asked for, out loud or typed.
for (const [t, sel] of [['play a game with me', '.pm-plmenu'], ["I'm bored", '.pm-plmenu'], ['play rock paper scissors', '.pm-plhand'], ["let's play star catch", '.pm-plcatcher']]) {
  await ask(t); check(await until(s => document.querySelector(s), sel), `"${t}" opens it`); await page.evaluate(() => window.pine.home()); await wait(500); }
await page.evaluate(() => window.pine.send({ type: 'open', app: 'notes' })); await wait(900); await ask('play a game'); check(await until(() => document.querySelector('.pm-plmenu')), 'also from inside an app'); await page.evaluate(() => window.pine.home()); await wait(600);
for (const [t, re] of [['tell me a joke', /[?.] /], ['flip a coin', /Heads|Tails/], ['roll the dice', /makes \d+/]]) { await ask(t); await until(s => new RegExp(s).test((document.querySelector('.p-toast') || {}).textContent || ''), re.source); check(re.test(await text('.p-toast')), `"${t}": ${(await text('.p-toast')).trim()}`); }

// Fireworks, and New Year.
await ask('show me fireworks'); check(await until(() => document.querySelector('.pm-works canvas')), '"show me fireworks" lights the sky'); await wait(2500); await shot('play-fireworks');
await page.mouse.click(190, 300); await wait(200); check(!(await has('.pm-works')), 'a tap ends them');
await page.evaluate(() => window.pine.home()); await wait(400);
await page.evaluate(() => window.pinePlay.debug({ at: '2026-12-31T23:59:56.500' })); await wait(200);
check(/^[1-4]$/.test(await text('.pm-count')), `the last seconds of the year are counted (${await text('.pm-count')})`); await shot('play-count');
check(await until(() => /Happy New Year 2027!/.test((document.querySelector('.pm-workswords') || {}).textContent || '')), 'then "Happy New Year 2027!" with fireworks'); await wait(1800); await shot('play-newyear');
check(!(await has('.pm-count')), 'the count is gone');
await page.evaluate(() => { window.pine.back(); window.pinePlay.debug({ at: '2027-01-01T09:00:00' }); }); await wait(300);
check(!(await has('.pm-works')), 'only once a year');
await page.evaluate(() => { window.pinePlay.debug({ at: '2028-01-01T09:00:00' }); }); await wait(300);
check(/2028/.test(await text('.pm-workswords')), 'slept through midnight: greeted on January 1');
await page.evaluate(() => window.pinePlay.shut());
await page.evaluate(() => { window.pineSpace.debug({ calm: true }); window.pinePlay.fireworks({ words: 'Hi' }); }); check(!(await has('.pm-works canvas')) && /Hi/.test(await text('.pm-workswords')), 'calm mode: the words, no bursts');
await browser.close(); proc.kill();
