// The Messages app: Joy chats (peer to peer) and texts in one list.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/messages.mjs <path to webview_host> [screenshot dir]
// The p2p network is off here (PINEOS_CHAT_NET=off): messages queue, which
// is what a chat with someone offline looks like. vendor/joy-chat's own
// tests send between two nodes over libp2p.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-msg-'));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(data, 'data'), PINEOS_CHAT_NET: 'off' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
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

// My address: a jc… address, and a name people will see.
await page.click('text=My address'); await settle();
const addr = await page.inputValue('#msg-addr');
check(/^jc[0-9a-f]{40}$/.test(addr), `my address ${addr}`);
await page.fill('#msg-name', 'Terry');
await page.click('text=Save name'); await settle();
check(await page.isVisible('h3:text-is("Terry")'), 'name saved');
check(await page.isVisible('text=Same address on all your devices'), 'device link card');
await page.fill('#msg-link', 'joylink-nonsense');
await page.click('text=Use this address'); await settle();
check((await page.content()).includes('network is off') || (await page.content()).includes('still connecting'), 'link explains the network is off');
await shot('messages-me');
await back();
check(!(await page.isVisible('text=Same address on all your devices')), 'back closes My address');

// A chat with someone by address. They're offline: it waits.
const ann = 'jc' + 'a1'.repeat(20);
await page.click('[aria-label="New chat"]'); await settle();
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
await page.click('[aria-label="New chat"]'); await settle();
await page.fill('#msg-to', `${ann}, ${bob}`);
await page.fill('#msg-title', 'Family');
await page.click('text=Start chat'); await settle();
check(await page.isVisible('.m-head b:text-is("Family")'), 'group opens');
await page.fill('#msg-body', 'Dinner Sunday?');
await page.click('.m-compose button'); await settle();
check(await page.isVisible('.m-bubble.mine:has-text("Dinner Sunday?")'), 'group message shows');
await back();
check(await page.isVisible('.m-row:has-text("Family · group")'), 'group in the list');

// Search.
await page.fill('#messages-q', 'dinner'); await page.waitForTimeout(600);
check(await page.isVisible('.m-row:has-text("Family")') && !(await page.isVisible('.m-row:has-text("Hi Ann")')), 'search finds the group only');
await page.fill('#messages-q', ''); await page.waitForTimeout(600);

// A bad address is refused with a readable message.
await page.click('[aria-label="New chat"]'); await settle();
await page.fill('#msg-to', 'hello');
await page.click('text=Start chat'); await settle();
check((await page.content()).includes("isn&apos;t a chat address") || (await page.content()).includes("isn't a chat address"), 'bad address explained');
await shot('messages-list');

await browser.close();
proc.kill();
