// Drives the built-in apps in Chromium the way a user would on a phone,
// with the webview_host example standing in for the Android/iOS app.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/apps.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
mkdirSync(join(data, 'Files', 'Documents'), { recursive: true });
writeFileSync(join(data, 'Files', 'Documents', 'packing.txt'), 'Charger\nPinePhone case\nKeyboard');
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_FILES: join(data, 'Files') } });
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
// Slower machines (GitHub's runners) set PINE_TEST_SLOW, e.g. 3, to give each step longer.
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(200 * slow);
const back = async () => { await page.click('.p-back'); await settle(); };
// Joy Space turns the app to the front first (in 3D, ATOM or a nearer app can be in front of it).
const open = async app => { if (await page.evaluate(a => window.pineSpace && pineSpace.face('app:' + a), app)) await page.waitForTimeout(450); await page.click(`.p-app[data-app=${app}]`); await page.waitForSelector('.p-page'); await settle(); };

for (const app of ['clock', 'calendar', 'weather', 'notes', 'calc', 'contacts', 'files', 'browser'])
  check(await page.isVisible(`.p-app[data-app=${app}]`), `home has ${app}`);
await shot('apps-home');

// Calculator.
await open('calc');
for (const k of ['1', '2', '×', '3', '+', '4']) await page.click(`.a-key:text-is("${k}")`);
await settle();
check((await page.textContent('.a-calc-out')) === '40', 'calculator shows the live answer');
await page.click('.a-key:text-is("=")'); await settle();
check((await page.textContent('.a-calc-out')) === '40' && (await page.textContent('.a-calc-screen small')).includes('12×3+4'), 'equals keeps the sum above');
await page.click('text=Scientific'); await settle();
await page.click('.a-key:text-is("AC")');
for (const k of ['√', '8', '1', ')']) await page.click(`.a-key:text-is("${k}")`);
check((await page.textContent('.a-calc-out')) === '9', 'scientific keys');
await shot('apps-calc');
await back();

// Notes: write one, it survives a refresh redraw while typing, search finds it.
await open('notes');
check(await page.isVisible('text=No notes yet'), 'notes empty state');
await page.click('[aria-label="New note"]'); await page.waitForSelector('#note-body');
await page.fill('#note-title', 'Groceries');
await page.fill('#note-body', 'Milk\nEggs\nCoffee');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check((await page.inputValue('#note-body')) === 'Milk\nEggs\nCoffee', 'typing survives a refresh');
await page.click('text=Save'); await page.waitForSelector('.a-note-card');
check((await page.textContent('.a-note-card b')) === 'Groceries', 'note saved');
await page.fill('#notes-q', 'coffee'); await page.waitForTimeout(500);
check((await page.locator('.a-note-card').count()) === 1, 'search finds it');
await page.fill('#notes-q', 'zzz'); await page.waitForTimeout(500);
check(await page.isVisible('text=Nothing matches'), 'search can come up empty');
await page.fill('#notes-q', ''); await page.waitForTimeout(500);
await page.click('.a-note-card'); await page.waitForSelector('#note-body');
await page.click('[aria-label="Delete"]');
check(await page.isVisible('text=Tap again to delete'), 'delete asks for a second tap');
await back();
check(await page.isVisible('.a-note-card'), 'back from the editor goes to the list');
await shot('apps-notes');
await back();

// Clock: timer from a preset counts down; alarm added; stopwatch runs.
await open('clock');
await page.click('.a-tabs button:text-is("Timers")'); await settle();
await page.click('.a-presets .a-chip:text-is("5 min")'); await page.waitForSelector('.a-timer');
const t1 = await page.textContent('.a-ring b');
await page.waitForTimeout(1300);
const t2 = await page.textContent('.a-ring b');
check(t1 !== t2 && /^4:5\d$/.test(t2), `timer ticks (${t1} → ${t2})`);
await shot('apps-timer');
await page.fill('#timer-min', '1h 30m'); await page.fill('#timer-label', 'Roast'); await page.click('.a-form >> text=Start'); await settle();
check(await page.isVisible('.a-timer:has-text("Roast") >> text=1 h 30 min') && (await page.inputValue('#timer-min')) === '', 'custom timer with a label; the form clears');
await page.click('.a-timer:has-text("Roast") >> text=Pause'); await settle();
check(await page.isVisible('.a-timer:has-text("Roast") >> text=Resume'), 'timer pauses');
await page.click('.a-timer:has-text("Roast") >> [aria-label="Cancel timer"]'); await settle();
check((await page.locator('.a-timer').count()) === 1, 'timer cancelled');
await page.click('.a-tabs button:text-is("Alarms")'); await settle();
await page.fill('#alarm-time', '06:30');
await page.selectOption('#alarm-days', 'weekdays');
await page.click('text=Add alarm'); await page.waitForSelector('.a-alarm');
check((await page.textContent('.a-alarm b')) === '6:30 AM' && (await page.textContent('.a-alarm small')).includes('Weekdays'), 'alarm added');
await page.click('.a-switch'); await settle();
check(await page.isVisible('.a-alarm.off'), 'alarm switched off');
await page.click('.a-tabs button:text-is("Stopwatch")'); await settle();
await page.click('.a-round:text-is("Start")'); await page.waitForTimeout(600);
check((await page.textContent('.a-sw-time')) !== '00:00.00', 'stopwatch runs');
await page.click('.a-round:text-is("Stop")'); await settle();
await back();
check(await page.evaluate(() => [...document.querySelectorAll('.p-glance .p-chip[data-open]')].some(c => { const t = document.querySelector(`.pm-spacepage .p-app[data-app=${c.dataset.open}] .pm-sub`); return t && t.textContent === c.textContent.trim(); })), 'home shows what is coming up under its app');

// Contacts: add one, then call from the card.
await open('contacts');
await page.click('[aria-label="New contact"]'); await page.waitForSelector('#ct-name');
await page.fill('#ct-name', 'Mom'); await page.fill('#ct-phone', '+1 555 0100');
await page.click('text=Save'); await page.waitForSelector('.a-person');
check(await page.isVisible('.a-avatar.big:text-is("M")'), 'contact card');
await shot('apps-contact');
await page.fill('#ct-sms', 'On my way'); await page.click('.a-form >> text=Send'); await settle();
check(sent.some(a => a.method === 'sms.send' && a.args.to === '+1 555 0100' && a.args.body === 'On my way') && await page.isVisible('text=Text sent to'), 'text from a contact');
await page.click('.a-action:has-text("Edit")'); await page.waitForSelector('#ct-email');
await page.fill('#ct-email', 'mom@example.com'); await page.click('text=Save'); await page.waitForSelector('.a-person');
check(await page.isVisible('text=mom@example.com'), 'editing a contact');
await page.click('.a-action:has-text("Call")'); await page.waitForSelector('.p-call.end');
check(sent.some(a => a.type === 'app_call' && a.method === 'phone.dial' && a.args.number === '+1 555 0100'), 'call from a contact');
await back();

// Joy uses the contact and the apps.
await page.click('.p-ask'); await settle();
await page.fill('#joy-input', 'call mom'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('text=Yes, do it');
check(await page.isVisible('text=Mom (+1 555 0100)'), 'Joy resolves "Mom" from Contacts');
await page.click('text=Not now'); await settle();
await page.fill('#joy-input', 'add dentist tomorrow at 3pm to my calendar'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('text=Added "Dentist" tomorrow at 3:00 PM.');
check(true, 'Joy adds a calendar event');
await page.fill('#joy-input', 'add oat milk to my groceries note'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('text=Added to Groceries.');
check(true, 'Joy appends to a note');
await shot('apps-joy');
await page.click('.p-scrim', { position: { x: 30, y: 40 } }); await settle();

// Calendar shows Joy's event.
await open('calendar');
check(await page.isVisible('.a-event:has-text("Dentist")') && await page.isVisible('.a-day.sel .a-dots'), 'calendar shows the event on its day');
await page.click('.a-day.today'); await settle();
check(await page.isVisible('text=Nothing planned'), 'picking another day');
await page.click('[aria-label="New event"]'); await page.waitForSelector('#ev-title');
await page.fill('#ev-title', 'Team lunch'); await page.fill('#ev-time', '12:30'); await page.fill('#ev-place', 'Cafe');
await page.click('text=Add event'); await page.waitForSelector('.a-event');
check(await page.isVisible('.a-event:has-text("Team lunch") >> text=12:30 PM · Cafe'), 'adding an event by hand');
await page.tap('.a-event:has-text("Team lunch") b'); await page.waitForSelector('.a-evpage');
check(await page.isVisible('.a-evpage h3:text-is("Team lunch")') && await page.isVisible('.a-evpage >> text=12:30 PM') && await page.isVisible('.a-evpage >> text=Cafe') && await page.isVisible('text=Directions'), 'tapping an event opens it');
await shot('apps-event');
await back();
check(await page.isVisible('.a-cal') && await page.isVisible('.a-event:has-text("Team lunch")'), 'and Back returns to the month');
await page.tap('.a-event:has-text("Dentist") small'); await page.waitForSelector('.a-evpage h3:text-is("Dentist")');
check(true, 'one that is coming up opens too');
await back();
await page.click('[aria-label="Next month"]'); await settle();
check((await page.textContent('.a-cal-head b')).length > 0, 'month paging');
await shot('apps-calendar');
await back();

// Files: open a folder and a text file; Back climbs out.
await open('files');
await page.click('.a-file:has-text("Documents")'); await settle();
await page.click('.a-file:has-text("packing.txt")'); await settle();
check((await page.textContent('.a-preview pre')).includes('PinePhone case'), 'reads a text file');
await back(); await back();
check(await page.isVisible('.a-file:has-text("Documents")'), 'back to the top folder');
await page.fill('#files-new', 'Trips'); await page.click('.a-form >> text=Make'); await settle();
check(await page.isVisible('.a-file:has-text("Trips")'), 'new folder');
await back();

// Browser: a search goes out as a Chromium launch.
await open('browser');
await page.fill('#br-url', 'pine64 news'); await page.press('#br-url', 'Enter'); await settle();
check(sent.some(a => a.method === 'browser.open' && a.args.url === 'pine64 news'), 'browser search sent');
check(await page.isVisible('text=Search: pine64 news'), 'search kept in history');
await shot('apps-browser');
await back();

// Search: apps, people, notes, sums; a result opens the right place.
await page.click('.p-find'); await page.waitForSelector('#search-q');
await page.fill('#search-q', 'mom'); await page.waitForSelector('.a-hit.contact');
check(await page.isVisible('.a-hit.contact:has-text("Mom")') && await page.isVisible('.a-hit.joy'), 'search finds a contact and offers Joy');
await page.fill('#search-q', '12*12'); await page.waitForSelector('.a-hit.math');
check((await page.textContent('.a-hit.math b')) === '= 144', 'search does sums');
await page.fill('#search-q', 'grocer'); await page.waitForSelector('.a-hit.note');
await page.click('.a-hit.note'); await page.waitForSelector('#note-body');
check((await page.inputValue('#note-body')).includes('oat milk'), 'a note result opens the note, with what Joy added');
await back(); await back();

// Joy Store: Telegram comes installed; get another app, it lands on the home screen.
check(await page.isVisible('.p-app.web:has-text("Telegram")'), 'Telegram is on the home screen');
await page.click('.p-app.web:has-text("Telegram")'); await settle();
check(sent.some(a => a.method === 'store.launch' && a.args.id === 'telegram'), 'Telegram tile launches it');
check(await page.isVisible('.p-app.web:has-text("WhatsApp")'), 'WhatsApp is on the home screen');
await open('store');
await page.click('.a-store-card:has-text("Maps") >> text=Get'); await settle();
check(await page.isVisible('.a-store-card:has-text("Maps") >> text=Open'), 'installing from the Joy Store');
await page.fill('#st-name', 'My Shop'); await page.fill('#st-url', 'shop.example.com'); await page.click('.a-form >> text=Add'); await settle();
check(await page.isVisible('.a-store-card:has-text("My Shop")'), 'adding your own app');
await shot('apps-store');
await back();
check(await page.isVisible('.p-app.web:has-text("Maps")') && await page.isVisible('.p-app.web:has-text("My Shop")'), 'new apps are on the home screen');
await shot('apps-home');

// Joy: a suggestion chip, and two things in one request.
await page.click('.p-ask'); await settle();
if (await page.locator('.pm-newchat').count()) { await page.click('.pm-newchat'); await settle(); } // suggestions show on an empty chat
await page.click('.p-suggest button:has-text("What\'s my day?")');
await page.waitForSelector('.p-msg.joy:has-text("Battery")');
check(true, 'a suggestion chip gets a briefing');
await page.fill('#joy-input', 'set a timer for 3 minutes and find coffee shops on maps'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy:has-text("Timer set for 3 min.")');
check(await page.isVisible('.p-msg.joy:has-text("Maps")'), 'Joy does two things from one request');
await page.fill('#joy-input', 'call mom on whatsapp'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy:has-text("wa.me/15550100")');
check(true, 'Joy opens a WhatsApp chat with a contact');
await page.fill('#joy-input', 'send mom a whatsapp saying running late'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy:has-text("wa.me/15550100?text=running%20late")');
check(true, 'Joy drafts a WhatsApp message to a contact');
await page.fill('#joy-input', 'make a folder called Trips'); await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy:has-text("Made the folder Trips.")');
check(true, 'Joy makes a folder');
await page.fill('#joy-input', 'whatsapp nobody'); await page.press('#joy-input', 'Enter');
await page.waitForSelector(".p-msg.joy:has-text(\"don't have a phone number for nobody\")");
check(true, 'Joy says so when there is no number');
await shot('apps-joy');
await page.click('.p-scrim', { position: { x: 30, y: 40 } }); await settle();

// Weather without internet in this build still explains itself.
await open('weather');
check(await page.isVisible('text=Where are you?'), 'weather asks for a city');
await shot('apps-weather');

await browser.close();
proc.kill();
