// Tapping a notification opens what it is about: the phone's own on the home screen and
// the rundown, and Joy's own (Messages, Clock, Calendar, Phone).
// A file stands in for the phone's notification shade (PINEOS_TEST_NOTES); what a real
// phone would open is written next to it.
//   node crates/pine-mobile/tests/notes_open.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { writeFileSync, mkdtempSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const dir = mkdtempSync(join(tmpdir(), 'pine-open-')), notes = join(dir, 'notes.json');
const n = (key, app, pkg, title, text, category = 'msg') => ({ key, app, package: pkg, title, text, category, reply: category === 'msg' });
const dana = n('t1', 'Telegram', 'org.telegram.messenger', 'Dana', 'Are we still on for Friday?');
const invoice = n('g1', 'Gmail', 'com.google.android.gm', 'Invoice 1042', 'Your invoice is ready', 'email');
const mom = n('s1', 'Messages', 'com.google.android.apps.messaging', 'Mom', 'Dinner Sunday?');
const put = items => writeFileSync(notes, JSON.stringify({ enabled: true, items }));
put([dana, invoice]);
// Two Joy chats with something new.
const chats = [['a1'.repeat(8), 'Family', 'See you at six'], ['b2'.repeat(8), 'Garden club', 'Bring gloves']];
mkdirSync(join(dir, 'data', 'chat'), { recursive: true });
writeFileSync(join(dir, 'data', 'chat', 'conversations.json'), JSON.stringify(chats.map(([id, title, last_text], i) => ({ id, group: true, title, members: ['jc' + 'c3'.repeat(20)], last_at: 1_790_000_000 + i, last_text, unread: 1 }))));

const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(dir, 'data'), PINEOS_FILES: join(dir, 'Files'), PINEOS_CHAT_NET: 'off', PINEOS_TEST_NOTES: notes } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
// One line in, one line out, in turn: the page and this test both talk to the app.
let turn = Promise.resolve();
const tell = o => turn = turn.then(async () => { proc.stdin.write(o + '\n'); return JSON.parse((await lines.next()).value); });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
const sent = [];
let asking = 0; // answers the page is still waiting for
let hold = null; // while set, answers wait: the page still shows the older screen
await page.exposeFunction('pineHost', async json => {
  asking++;
  sent.push(JSON.parse(json));
  const html = await tell(json);
  if (hold) await hold;
  await page.evaluate(h => window.pine.render(h), html);
  asking--;
});
await page.setContent(JSON.parse((await lines.next()).value));
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
// Slower machines (GitHub's runners) set PINE_TEST_SLOW, e.g. 3, to give each step longer.
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
// Give a tap time to be sent, then wait until the app has answered, however long a busy machine takes.
const settle = async () => { await page.waitForTimeout(300 * slow); for (let i = 0; asking && i < 100; i++) await page.waitForTimeout(100); };
const act = async a => { await page.evaluate(a => window.pine.send(a), a); await settle(); };
// A page that opens may take a moment on a busy machine: wait for it, don't just look once.
const comes = (sel, text = '') => page.locator(sel, { hasText: text }).first().waitFor({ timeout: 5000 * slow }).then(() => true, () => false);
const opened = () => { try { return readFileSync(notes + '.opened', 'utf8'); } catch (_) { return ''; } };
const forget = () => rmSync(notes + '.opened', { force: true });
const opens = () => sent.filter(a => a.type === 'note_open').length;

// The home screen's card.
await settle();
await shot('note-on-home');
await page.tap('.p-notes .p-note span'); await settle();
check(opened() === 't1', 'a tap on the home screen card opens that very notification');
forget();
// A new one arrives above it, and the finger lands before the page has caught up.
let go; hold = new Promise(r => go = r);
put([mom, dana, invoice]);
await tell(JSON.stringify({ type: 'refresh' }));
await page.tap('.p-notes .p-note b'); await page.waitForTimeout(100); go(); hold = null; await settle();
check(opened() === 't1', 'and still the one that was under the finger when another just arrived');
forget();
const before = opens();
await page.tap('.p-notes .p-note .p-x'); await settle();
check(sent.some(a => a.type === 'dismiss' && a.id) && (await page.textContent('.p-notes .p-note b')) === 'Dana' && opens() === before && !opened(), 'the × still only dismisses');

// Swiped away, like Android's own. (A real finger: Chrome's own touch events.)
{
  const cdp = await page.context().newCDPSession(page);
  // `ms` long by the finger's own clock, however slow this machine is.
  const swipe = async (dx, dy, ms) => {
    const r = await page.locator('.p-notes .p-note').first().boundingBox(), x = r.x + r.width / 2, y = r.y + r.height / 2, t0 = Date.now() / 1000;
    const at = (type, k) => cdp.send('Input.dispatchTouchEvent', { type, timestamp: t0 + ms * k / 1000, touchPoints: type === 'touchEnd' ? [] : [{ x: x + dx * k, y: y + dy * k }] });
    await at('touchStart', 0);
    for (let k = 1; k <= 6; k++) await at('touchMove', k / 6);
    if (shots && dx > 100) await shot('note-swiping');
    await at('touchEnd', 1); await settle();
  };
  const top = () => page.textContent('.p-notes .p-note b');
  const cleared = () => sent.filter(a => a.type === 'dismiss').length;
  // The × above took Mom's card off; the stand-in phone still has it, so it is back after a moment.
  await page.waitForTimeout(2600); await act({ type: 'refresh' });
  check(await top() === 'Mom', `the newest is on top (${await top()})`);
  let was = cleared();
  await swipe(60, 0, 600);
  check(cleared() === was && await top() === 'Mom' && await page.locator('.p-notes .p-note').first().evaluate(n => Math.abs(new DOMMatrix(getComputedStyle(n).transform).e) < 1), 'pulled a little, it slides back');
  await swipe(0, 60, 100);
  check(cleared() === was, 'pulling it down does nothing');
  await swipe(220, 0, 900);
  check(cleared() === ++was && await top() === 'Dana', 'swiped right, it goes and the next one shows');
  put([dana, invoice]); // Android has cleared it by now
  await swipe(-80, 0, 90);
  check(cleared() === ++was && await top() === 'Invoice 1042', 'a quick flick left does it too');
  put([invoice]);
  await swipe(0, -40, 60);
  check(cleared() === ++was && !(await page.locator('.p-notes .p-note').count()), 'and up');
  check(!opened(), 'a swipe never opens one');
  put([mom, dana, invoice]); await page.waitForTimeout(2600); await act({ type: 'refresh' });
  check(await page.evaluate(() => !document.querySelector('#pine-root').classList.contains('pm-on-today')), 'nor changes the screen');
}

// The rundown's cards.
await page.click('.pm-stab[data-tab=today]'); await page.waitForTimeout(400 * slow);
const card = who => page.locator('.pm-today .pm-tcard', { has: page.locator(`b:text-is("${who}")`) });
await card('Invoice 1042').locator('b').tap(); await settle();
check(opened() === 'g1', 'a tap on a rundown card opens it');
forget();
await card('Mom').locator('.pm-topen').tap(); await settle();
check(opened() === 's1', 'and so does its Open button');
forget();
await card('Dana').locator("text=I'll handle it").tap(); await settle();
check(!opened() && await page.isVisible('.pm-today h4 >> text=For you'), 'its other buttons keep their own jobs');
await card('Dana').locator('text=Not important').tap(); await settle();
await page.locator('.pm-skip .pm-srow span').tap(); await settle();
check(opened() === 't1', 'one put aside opens too');
forget();

// Joy's own.
put([]);
await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(400 * slow);
const own = async (app, title, body = '') => {
  await tell(JSON.stringify({ bus: 'notify.post', params: { app, title, body } }));
  await act({ type: 'refresh' });
  await page.locator('.p-notes .p-note', { hasText: title }).locator('b').tap(); await settle();
};
await own('Messages', 'Family', 'See you at six');
check(await comes('.p-page', 'Family') && await comes('.p-page #msg-body') && !(await page.textContent('.p-page')).includes('Garden club'), 'a Joy message opens that conversation');
await shot('note-opened-chat');
await act({ type: 'back' }); await act({ type: 'back' }); await act({ type: 'back' });
check(!(await page.locator('.p-notes .p-note', { hasText: 'Family' }).count()), 'and is then read');
await tell(JSON.stringify({ bus: 'calendar.add', params: { title: 'Haircut', date: 'tomorrow', time: '3pm' } }));
await own('Calendar', 'Haircut', 'In 10 min');
check(await comes('.a-evpage h3', 'Haircut'), 'a calendar reminder opens that event');
await act({ type: 'back' }); await act({ type: 'back' });
for (const [app, title, has] of [['Clock', 'Timer done', 'Clock'], ['Calendar', 'Dentist', 'Calendar'], ['Phone', 'Missed call from Mom', 'Phone']]) {
  await own(app, title);
  check(await comes('.p-page', has), `${title} opens ${app}`);
  await act({ type: 'back' });
}
await own('Joy', 'Reminder', 'Water the plants');
check(await comes('.p-sheet'), 'a note from Joy opens Joy');
await act({ type: 'back' });
// Android's alert for a Joy message says which conversation it is about.
await act({ type: 'open_chat', id: 'chat:' + chats[1][0] });
check(await comes('.p-page', 'Garden club') && await comes('.p-page #msg-body'), "a message alert outside Joy opens its conversation");

await browser.close();
proc.kill();
