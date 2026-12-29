// The Messages app: Joy chats (peer to peer) and texts in one list.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/messages.mjs <path to webview_host> [screenshot dir]
// The p2p network is off here (PINEOS_CHAT_NET=off): messages queue, which
// is what a chat with someone offline looks like. vendor/joy-chat's own
// tests send between two nodes over libp2p.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-msg-'));
// Texts the phone already has: a long one with Mom, and a group.
const ago = m => Date.now() - m * 60_000;
const text = (i, number, name, direction, body, at, more = {}) => ({ id: `t${i}`, os: `sms-${i}`, kind: 'sms', number, name, direction, body, at, ...more });
mkdirSync(join(data, 'data'));
writeFileSync(join(data, 'data', 'log.json'), JSON.stringify({ next: 0, items: [
  ...Array.from({ length: 40 }, (_, i) => text(i, '+15550100001', 'Mom', i % 3 ? 'in' : 'out', `Text number ${i + 1}`, ago(100 - i), { unread: i === 38 })),
  text(60, '+15550100007', 'Grace', 'in', '[Picture]\nAt the lake! https://example.com/lake', ago(3000), { media: [{ id: 'part-1', kind: 'image' }] }),
  text(61, '+15550100007', 'Grace', 'out', 'Beautiful', ago(200)),
  text(62, '+15550100007', 'Grace', 'in', '[Picture]\n[Video]\n[Contact card]', ago(20), { media: [{ id: 'part-2', kind: 'image' }, { id: 'part-3', kind: 'video' }, { id: 'part-4', kind: 'file', name: 'Contact card' }] }),
  text(50, '+15550100003', 'Sam', 'in', 'Pizza on Friday?', ago(5), { group: ['+15550100001', '+15550100003'], title: 'Mom, Sam', unread: true }),
] }));
writeFileSync(join(data, 'data', 'contacts.json'), JSON.stringify({ next: 3, items: [{ id: 1, name: 'Ann Lee', phone: '555-010-0042' }, { id: 2, name: 'No Number' }] }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_CHAT_NET: 'off' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
const sent = [];
// The phone's own store of pictures (PhoneTexts.kt) stands in here: one opens, one is gone.
const photo = await page.evaluate(() => { const c = document.createElement('canvas'); c.width = 900; c.height = 600; const g = c.getContext('2d'), s = g.createLinearGradient(0, 0, 0, 600); s.addColorStop(0, '#7fb8ff'); s.addColorStop(.55, '#ffe2b0'); s.addColorStop(.56, '#2f6f9f'); s.addColorStop(1, '#123a5a'); g.fillStyle = s; g.fillRect(0, 0, 900, 600); g.fillStyle = '#fff3c4'; g.beginPath(); g.arc(640, 230, 60, 0, 7); g.fill(); return c.toDataURL('image/jpeg').split(',')[1]; });
await page.exposeFunction('pineHost', async json => {
  const a = JSON.parse(json); sent.push(a);
  if (a.what === 'textpic') { const r = a.id === 'part-1' ? { mime: 'image/jpeg', b64: photo } : { error: 'gone' }; return page.evaluate(h => window.pine.render(h), '\u0001' + JSON.stringify(r)); }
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
const settle = () => page.waitForTimeout(250 * slow);
const back = async () => { await page.click('.p-back'); await settle(); };

await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'open', app: 'messages' }))); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.m-row:has-text("Welcome to PineOS")'), 'texts from the modem are in the list');
check(await page.isVisible('text=Peer to peer: connecting…'), 'p2p status shows');
await shot('messages-empty');

// My Joy code: a QR code, a jc… address, and a name people will see.
await page.click('text=My Joy code'); await settle();
const addr = await page.inputValue('#msg-addr');
check(/^jc[0-9a-f]{40}$/.test(addr), `my address ${addr}`);
const shared = () => sent.filter(a => a.method === 'messages.share').length;
check(await page.isVisible('.m-qr') && await page.isVisible('text=Add your name below first'), 'my Joy code shows, and asks for a name');
await page.fill('#msg-name', 'Terry');
await page.click('text=Save name'); await settle();
check(await page.isVisible('h3:text-is("Terry")'), 'name saved');
check(await page.isVisible('text=Same address on all your devices'), 'device link card');
check(await page.isVisible("text=They scan this with Joy or their camera"), 'the code is ready to scan');
await shot('joy-code');
await page.click('text=Send as a link'); await settle();
const toast = await page.textContent('.p-toast');
const mine = (toast.match(/https:\/\/\S+#joyadd-[\w-]+/) || [])[0];
check(shared() === 1 && !!mine, 'my code goes out as a link');
await page.fill('#msg-link', 'joylink-nonsense');
await page.click('text=Use this address'); await settle();
check((await page.content()).includes('network is off') || (await page.content()).includes('still connecting'), 'link explains the network is off');
await shot('messages-me');
await back();
check(!(await page.isVisible('text=Same address on all your devices')), 'back closes My Joy code');

// A friend's Joy link, tapped: Joy opens their chat with their name on it. My own is refused.
// A made-up person's signed card.
const friend = 'joyadd-AQCAAp7_XtpxS8uMzYCLi6L7D8tH6i6kpwd2XMMYbmMs8RGcq3gabewKOlYqJYXjXpEMjpIVl2OiXQsWXlXMiWSVWKh7dJJck3n1tG7JKJYe_fi7bTopRE_5MCllAx573hmj1ppno2v-io9msb36L0Yi4XaFNCLVUsqB-8ULVidjLzbLf8GYY0_fZLIUzaFCHPzw4xsCQW5u';
{
  await page.evaluate(t => window.pine.ask(t), `joy://add?c=${friend}`); await page.waitForSelector('.m-head'); await settle();
  check(await page.isVisible('.m-head b:text-is("Ann")') && await page.isVisible('text=Added Ann. Say hello!'), "a friend's code opens their chat by name");
  await shot('joy-code-added');
  await back();
}
await page.evaluate(t => window.pine.ask(t), mine); await settle();
check((await page.content()).includes('your own Joy code'), 'my own code is explained');
await page.evaluate(() => window.pine.back()); await settle();
await page.click('[aria-label="New message"]'); await settle();
check(await page.isVisible('text=Scan their Joy code') && await page.isVisible('text=Show my code'), 'a new chat offers scanning');
await shot('joy-code-new');
await back();

// A chat with someone by address. They're offline: it waits.
const ann = 'jc' + 'a1'.repeat(20);
await page.click('[aria-label="New message"]'); await settle();
await page.fill('#msg-to', ann);
await page.click('text=Start chat'); await settle();
check(await page.isVisible('text=End-to-end encrypted'), 'chat opens, encrypted note');
await page.fill('#msg-body', 'Hi Ann, this is my phone');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("Hi Ann, this is my phone")'), 'my message shows');
check(await page.isVisible('text=Waiting for them to come online'), 'queued until they are online');
check((await page.inputValue('#msg-body')) === '', 'box cleared');
await shot('messages-chat');
await back();

// Note to self: always there; plain notes stay as they are, and a note Joy
// can act on gets done, with Joy's answer under it.
check(await page.isVisible('.m-row:has-text("Note to self")'), 'Note to self is in the list');
check((await page.locator('.m-row').first().innerText()).includes('Note to self'), 'Note to self is at the top, above newer chats and texts');
await page.click('.m-row:has-text("Note to self")'); await settle();
check(await page.isVisible('text=Only you see this'), 'Note to self says it is only you');
await page.fill('#msg-body', 'buy bread');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("buy bread")'), 'a plain note shows');
check(!(await page.isVisible('.m-bubble:has-text("Joy")')), 'Joy leaves a plain note alone');
check(!(await page.isVisible('text=Waiting for them to come online')), 'a note waits for no one');
await page.fill('#msg-body', 'add milk to my grocery list');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble:not(.mine):has-text("Added to Grocery list")'), "Joy's answer shows under it");
check(await page.isVisible('.m-bubble:not(.mine) .m-from:text-is("Joy")'), "Joy's answer is labelled");
await page.fill('#msg-body', 'add eggs to my grocery list');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble:not(.mine):has-text("milk") >> nth=-1'), 'the answer shows the whole list');
await page.fill('#msg-body', 'call Mom');
await page.press('#msg-body', 'Enter'); await settle();
check((await page.locator('.m-bubble:not(.mine)').count()) === 2 && !(await page.isVisible('.p-call')), 'a call is never placed from a note');
await shot('messages-note-to-self');
await back();
check(await page.isVisible('.m-row:has-text("Hi Ann")'), 'conversation in the list');
check(await page.isVisible('text=1 waiting to go out'), 'waiting count');

// A group from several addresses.
const bob = 'jc' + 'b2'.repeat(20);
await page.click('[aria-label="New message"]'); await settle();
await page.fill('#msg-to', `${ann}, ${bob}`);
await page.fill('#msg-title', 'Family');
await page.click('text=Start chat'); await settle();
check(await page.isVisible('.m-head b:text-is("Family")'), 'group opens');
await page.fill('#msg-body', 'Dinner Sunday?');
await page.click('.m-compose button'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("Dinner Sunday?")'), 'group message shows');
await back();
check(await page.isVisible('.m-row:has-text("Family · group")'), 'group in the list');

// Texts: a conversation opens at its newest message, and a group is read here.
const mom = page.locator('.m-row', { has: page.locator('b:text-is("Mom")') });
check(await mom.locator('.m-badge').isVisible(), 'unread texts are counted');
await shot('messages-texts');
const listAt = await page.evaluate(() => { const b = document.querySelector('.p-page-body'); b.scrollTop = 40; return b.scrollTop; });
await mom.click(); await settle();
const end = () => page.evaluate(() => { const b = document.querySelector('.p-page-body'); return b.scrollHeight - b.scrollTop - b.clientHeight; });
check(await page.isVisible('.m-bubble:has-text("Text number 40")') && await end() < 5, 'a long conversation opens at its newest text');
await shot('messages-text-thread');
await page.fill('#msg-body', 'See you soon');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("See you soon")') && await end() < 5, 'my answer shows, still at the end');
await page.evaluate(() => { document.querySelector('.p-page-body').scrollTop = 0; });
await page.waitForTimeout(3500);
check(await page.evaluate(() => document.querySelector('.p-page-body').scrollTop) < 5, 'reading older texts is left alone');
await back();
check(await page.evaluate(() => document.querySelector('.p-page-body').scrollTop) === listAt, 'the list is where it was');
check(!(await mom.locator('.m-badge').isVisible()), 'opened texts are read');
await page.click('.m-row:has-text("Mom, Sam")'); await settle();
check(await page.isVisible('.m-from:text-is("Sam")') && !(await page.isVisible('#msg-body')) && await page.isVisible('text=Open it there'), 'a group text says who wrote, and is answered in the texting app');
await shot('messages-group-text');
await back();

// + texts a regular number or a contact, as well as starting a Joy chat.
await page.click('[aria-label="New message"]'); await settle();
check(await page.isVisible('text=Or start a Joy chat') && await page.isVisible('#msg-to'), 'both kinds of message are offered');
const someone = page.locator('.m-to').first();
const contact = (await someone.count()) ? (await someone.locator('b').innerText()) : '';
check(contact === 'Ann Lee' && await page.locator('.m-to').count() === 1, 'contacts with a number are listed');
await shot('messages-new');
await page.fill('#msg-who', '(555) 010-0077'); await page.waitForTimeout(900 * slow);
check(await page.isVisible('.m-to:has-text("Text (555) 010-0077")'), 'a typed number can be texted');
await page.click('.m-to:has-text("Text (555) 010-0077")'); await settle();
check(await page.isVisible('text=regular text (SMS)'), 'a text conversation opens');
await page.fill('#msg-body', 'Hello there');
await page.press('#msg-body', 'Enter'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("Hello there")'), 'the text goes out');
await back();
check(await page.isVisible('.m-row:has-text("Hello there")') && !(await page.isVisible('#msg-who')), 'and is in the list');
await page.click('[aria-label="New message"]'); await settle();
await page.click(`.m-to:has-text("${contact}")`); await settle();
check(await page.isVisible(`.m-head b:text-is("${contact}")`), 'a contact opens by name');
await back();

// Search.
await page.fill('#messages-q', 'dinner'); await page.waitForTimeout(600);
check(await page.isVisible('.m-row:has-text("Family")') && !(await page.isVisible('.m-row:has-text("Hi Ann")')), 'search finds the group only');
await page.fill('#messages-q', ''); await page.waitForTimeout(600);

// A bad address is refused with a readable message.
await page.click('[aria-label="New message"]'); await settle();
await page.fill('#msg-to', 'hello');
await page.click('text=Start chat'); await settle();
check((await page.content()).includes("isn&apos;t a chat address") || (await page.content()).includes("isn't a chat address"), 'bad address explained');
await shot('messages-list');

// Pictures in texts.
await page.evaluate(() => window.pine.home()); await settle();
await page.evaluate(() => window.pine.send({ type: 'open', app: 'messages' })); await page.waitForSelector('.m-row:has-text("Grace")'); await settle();
await shot('texts-list');
await page.click('.m-row:has-text("Grace")'); await page.waitForSelector('.m-pic.has');
await page.waitForFunction(() => /Tap to see it in your texting app/.test(document.querySelector('[data-pic="part-2"]').textContent));
check(await page.evaluate(() => document.querySelector('.m-call').getBoundingClientRect().top) > 0, 'the call button stays in sight');
check(await page.evaluate(() => document.querySelector('[data-pic="part-1"] img').getBoundingClientRect().height) > 100, 'a picture in a text shows');
check(!(await page.textContent('.m-thread')).includes('[Picture]'), 'without the words that stood for it');
check(await page.evaluate(() => { const b = document.querySelector('.p-page-body'); return b.scrollHeight - b.scrollTop - b.clientHeight; }) < 4, 'the newest message stays in view as pictures open');
check(await page.locator('.m-when').count() === 3, 'a day and time after each pause');
await shot('texts-pictures');
const asked = () => sent.filter(a => a.what === 'textpic' && a.max === 900).length, before = asked();
await page.waitForTimeout(3300);
await page.evaluate(() => window.pine.send({ type: 'open_joy' })); await page.waitForSelector('.p-sheet');
await page.evaluate(() => window.pine.back()); await settle();
check(await page.locator('.m-pic.has').count() === 1 && asked() === before, 'a redraw keeps the picture without asking the phone again');
await page.click('[data-pic="part-1"]'); await page.waitForSelector('.m-viewer');
await page.waitForTimeout(300 * slow); await shot('texts-viewer');
await page.click('.m-viewer [data-do=save]'); await settle();
check(sent.some(a => a.method === 'messages.media' && a.args.do === 'save' && a.args.id === 'part-1'), 'Save keeps it in the gallery');
await page.evaluate(() => window.pine.back()); await settle();
check(await page.locator('.m-viewer').count() === 0 && await page.isVisible('.m-thread'), 'Back closes the picture and stays in the conversation');
await page.click('.m-file:has-text("Play video")'); await settle();
check(sent.some(a => a.method === 'messages.media' && a.args.do === 'open' && a.args.id === 'part-3'), 'a video opens in the phone\'s player');
await page.click('.m-url'); await settle();
check(sent.some(a => a.method === 'browser.open' && a.args.url === 'https://example.com/lake'), 'a link in a text opens');
await page.click('.m-call'); await page.waitForSelector('.p-oncall');
check(sent.at(-1).args.number === '+15550100007', 'the call button calls them');
await page.click('.p-call.end'); await settle();
await browser.close();
proc.kill();
