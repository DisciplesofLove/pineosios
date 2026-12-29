// The Phone screen in Chromium, the way a thumb uses it: recent calls, contacts, keypad.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/phone.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-phone-'));
mkdirSync(join(data, 'data'), { recursive: true });
const names = ['Mom', 'Ann Lee', 'Bo Carter', 'Dentist', 'Grace Kim', 'Luis Ortega', 'Sam Reed', 'Priya Shah', 'Uncle Joe', 'Vera Long', 'Will Novak', 'Zoe Hart'];
writeFileSync(join(data, 'data', 'contacts.json'), JSON.stringify({ next: 20, items: [...names.map((name, i) => ({ id: i + 1, name, phone: `555-010-00${10 + i}`, favorite: i === 0 })), { id: 19, name: 'No Number' }] }));
const now = Date.now(), min = 60_000;
const call = (n, direction, ago, secs, number = `+155501000${10 + n}`) => ({ id: `android-${ago}`, kind: 'call', number, direction, at: now - ago * min, secs });
writeFileSync(join(data, 'data', 'log.json'), JSON.stringify({ next: 1, items: [
  call(3, 'out', 9000, 95), call(6, 'in', 3000, 3900), call(0, 'in', 1600, 240), call(0, 'out', 300, 0, '+15550109999'),
  { ...call(0, 'in', 200, 0, ''), direction: 'missed' }, call(1, 'missed', 21, 0), call(1, 'missed', 20, 0), call(0, 'out', 5, 60)] }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_CHAT_NET: 'off' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  sent.push(JSON.parse(json));
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
});
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(250 * slow);
const dialled = () => sent.filter(a => a.method === 'phone.dial' || a.type === 'dial').map(a => a.number || a.args.number);
const tab = async t => { await page.click(`.a-phonetabs button:text-is("${t}")`); await settle(); };
const fits = () => page.evaluate(() => { const b = document.querySelector('.p-page-body'); return b.scrollWidth <= b.clientWidth; });

await page.evaluate(() => window.pineHost(JSON.stringify({ type: 'open', app: 'phone' })));
await page.waitForSelector('.a-callto'); await settle();
const rows = await page.locator('.a-callto b').allTextContents();
check(rows.join() === 'Mom,Ann Lee,Private number,+15550109999,Mom,Sam Reed,Dentist', `recent calls, newest first, with names (${rows})`);
check((await page.locator('.a-callto.missed').nth(0).textContent()).includes('(2)'), 'two missed calls in a row are one line');
check(await page.locator('.a-callto:has-text("Private number") button').count() === 1 && await page.locator('.a-callto:has-text("Private number") button').isDisabled(), 'a hidden number can\'t be called back');
check(await fits(), 'recents fit the screen');
await shot('phone-recents');
await page.click('.a-callto >> nth=1 >> .a-contact'); await page.waitForSelector('.p-call.end');
check(dialled().join() === '+15550100011', 'tapping a recent call calls back');
await page.click('.p-call.end'); await page.waitForSelector('.a-callto');
check(await page.locator('.a-phonetabs .on').textContent() === 'Recents', 'hanging up goes back to recents');

await tab('Contacts');
check(await page.locator('.a-callto').count() === 13, 'every contact is listed');
check(await page.locator('.a-callto b').first().textContent() === 'Mom', 'favorites come first');
check(await page.locator('.a-callto:has-text("No Number") .a-callicon').count() === 0, 'no call button without a number');
check(await fits(), 'contacts fit the screen');
await shot('phone-contacts');
await page.evaluate(() => { document.querySelector('.p-page-body').scrollTop = 200; });
await page.waitForTimeout(3300);
check(await page.evaluate(() => document.querySelector('.p-page-body').scrollTop) === 200, 'a background refresh keeps your place in the list');
await page.locator('#phone-q').pressSequentially('gra', { delay: 60 });
await page.waitForFunction(() => document.querySelectorAll('.a-callto').length === 1);
check(await page.inputValue('#phone-q') === 'gra' && await page.evaluate(() => document.activeElement.id) === 'phone-q', 'searching keeps the words and the keyboard');
await page.click('.a-callto .a-contact'); await page.waitForSelector('.p-call.end');
check(dialled().at(-1) === '555-010-0014', 'tapping a contact calls them');
await page.click('.p-call.end'); await page.waitForSelector('.a-callto');

await tab('Keypad');
for (const k of ['5', '5', '5']) await page.click(`.p-keys .p-key:text-is("${k}")`);
await page.click('.p-call'); await page.waitForSelector('.p-call.end');
check(dialled().at(-1) === '555', 'the keypad still dials');
check(await page.textContent('.p-oncall h3') === '555', 'the call screen says who with');
await shot('phone-call');
// Elsewhere in Joy the call stays in sight, with End.
await page.click('.p-back'); await page.waitForSelector('.p-callbar'); await settle();
await shot('phone-callbar-home');
check(await page.evaluate(() => { const b = document.querySelector('.p-callend').getBoundingClientRect(); return document.elementFromPoint(b.x + b.width / 2, b.y + b.height / 2)?.className === 'p-callend'; }), 'End on the home screen is on top and can be tapped');
await page.click('.p-callback'); await page.waitForSelector('.p-oncall');
await page.click('.p-call.end'); await page.waitForSelector('.a-callto'); await tab('Keypad');
// Nothing typed: Call brings the last number back, as phones do.
await page.click('.p-call'); check(await page.textContent('.p-number') === '555', 'Call with nothing typed brings back the last number');
for (let i = 0; i < 3; i++) await page.click('[aria-label="Delete"]');
for (const k of ['2', '6', '6']) await page.click(`.p-keys .p-key:text-is("${k}")`);
check((await page.textContent('.p-match')).startsWith('Ann Lee'), 'the keypad finds Ann by the letters on the keys');
await shot('phone-keypad');
await page.click('.p-hit'); await page.waitForSelector('.p-call.end');
check(dialled().at(-1) === '555-010-0011', 'and a tap calls her');
await page.click('.p-call.end'); await page.waitForSelector('.p-keys');
// The phone's Home button: whatever is open closes.
await page.evaluate(() => window.pine.home()); await settle();
check(await page.locator('.p-page').count() === 0, 'the Home button closes Phone');
await page.evaluate(() => window.pine.send({ type: 'open', app: 'phone' })); await page.waitForSelector('.a-phonetabs');

await tab('Contacts');
await page.click('[aria-label="Text Ann Lee"]'); await settle();
check((await page.textContent('.p-page')).includes('Ann Lee') && await page.locator('.a-callto').count() === 0, 'the text button opens the conversation');
await browser.close(); proc.kill();
