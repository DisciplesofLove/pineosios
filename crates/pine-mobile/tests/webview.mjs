// Drives the shell page in Chromium the way a user would on a phone, with
// the webview_host example standing in for the Android/iOS app.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/webview.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'] });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
// The "app": forward each action to Rust, render the answer.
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
const settle = () => page.waitForTimeout(150 * slow);

check(await page.isVisible('.pm-spacepage') && await page.isVisible('.p-ask >> text=Ask Joy'), 'home screen renders (Joy Space)');
check(/\d/.test(await page.textContent('.p-status > span:first-child')), 'clock filled in from the device');
await shot('mobile-home');

await page.click('.p-ask'); await settle();
await page.fill('#joy-input', 'text +15551234 on my way');
await page.press('#joy-input', 'Enter');
await page.waitForSelector('text=Yes, do it');
check(true, 'Joy asks before texting');
await shot('mobile-joy-confirm');
await page.click('text=Yes, do it');
await page.waitForSelector('.p-msg.joy:not(.p-dots) >> nth=-1');
await settle();
check(sent.some(a => a.type === 'confirm' && a.yes), 'confirmation sent');
await page.click('.p-scrim', { position: { x: 10, y: 10 } }); await settle();

// All apps: the phone's own apps in a drawer (samples in this preview).
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer .pm-aapp');
check((await page.locator('.pm-aapp').count()) === 4, 'All apps drawer lists the phone\'s apps');
await page.waitForTimeout(350); await shot('mobile-all-apps');
await page.fill('#pm-appsearch', 'ma');
check((await page.locator('.pm-aapp:visible').count()) === 1, 'search narrows the drawer');
await page.waitForTimeout(3300); // a background refresh keeps the search
check((await page.inputValue('#pm-appsearch')) === 'ma' && (await page.locator('.pm-aapp:visible').count()) === 1, 'search survives refresh');
await page.click('.pm-aapp:visible'); await settle();
check(sent.some(a => a.type === 'launch' && a.package === 'sample.maps'), 'tapping an app launches it by package');
check(!(await page.isVisible('.pm-drawer')), 'drawer closes after launching');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.click('.pm-dclose'); await settle();
check(!(await page.isVisible('.pm-drawer')) && await page.isVisible('.pm-all'), 'drawer closes back to home');
// Press and hold an app in the drawer to keep it on the home screen; hold it there to take it off.
const holdOn = async sel => { if (await page.evaluate(sel => { const t = document.querySelector(sel); const b = t && t.closest('.pm-spacepage .p-app'); return !!(b && window.pineSpace.face(b.dataset.key)); }, sel)) await page.waitForTimeout(450); let b = null; for (let n = 0; n < 20 && !b; n++) { b = await page.locator(sel).first().boundingBox(); if (!b) await page.waitForTimeout(100); } await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2); await page.mouse.down(); await page.waitForTimeout(750); await page.mouse.up(); await settle(); };
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer .pm-aapp');
await holdOn('.pm-aapp[data-name=maps]');
check(await page.isVisible('.pm-msheet >> text=Add to home screen') && (await page.locator('.pm-pin').count()) === 0, 'press and hold shows a menu and changes nothing by itself');
await page.click('.pm-mcancel'); await settle();
check(!(await page.isVisible('.pm-menu')) && await page.isVisible('.pm-drawer'), 'Cancel closes the menu');
await holdOn('.pm-aapp[data-name=maps]');
await shot('mobile-app-menu');
await page.click('.pm-mpin'); await settle();
check(!(await page.isVisible('.pm-drawer')) && (await page.locator('.p-apps .pm-pin').count()) === 1 && (await page.textContent('.pm-pin span')) === 'Maps', 'press and hold puts a phone app on the home screen');
await shot('mobile-home-pinned');
// The rundown is the screen to the left of the apps; the phone starts on the apps.
const onToday = () => page.evaluate(() => document.querySelector('#pine-root').classList.contains('pm-on-today'));
check((await page.locator('.pm-page.pm-today').count()) === 1 && !(await onToday()) && await page.isVisible('.pm-spacepage'), 'the rundown sits left of the apps and the phone starts on the apps');
await page.click('.pm-stab[data-tab=today]'); await page.waitForTimeout(320);
await page.waitForFunction(() => document.querySelector('#pine-root').classList.contains('pm-on-today'));
check(await page.isVisible('.pm-today h2 >> text=Good') && await page.isVisible('.pm-tsum') && !(await page.isVisible('.p-clock')), 'the rundown greets you and takes the screen');
await shot('mobile-rundown');
await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(320);
await page.waitForFunction(() => !document.querySelector('#pine-root').classList.contains('pm-on-today'));
// A finger swipe changes screens (touch events, as on the phone).
const fling = async (from, to) => { const c = await page.context().newCDPSession(page); const pt = x => [{ x, y: 600 }];
  await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: pt(from) });
  for (let n = 1; n <= 5; n++) await c.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: pt(from + (to - from) * n / 5) });
  await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }); await page.waitForTimeout(350); };
await fling(150, 320);
check(!(await onToday()), 'in Joy Space a drag looks around instead of changing screens');
await page.waitForTimeout(1500); // the space stops turning
await fling(8, 320);
check(await onToday(), 'swiping in from the left edge shows the rundown');
// On the rundown a swipe up is reading; it must not open All apps.
{ const c = await page.context().newCDPSession(page); // A refresh can swap the page just as it is measured: wait until it has a size.
  let box = null; for (let i = 0; i < 40 && !box; i++) { box = await page.locator('.pm-page.pm-today').boundingBox(); if (!box) await page.waitForTimeout(100); }
  const x = 190, y0 = Math.min(560, box.y + box.height - 20);
  await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y: y0 }] });
  for (let n = 1; n <= 5; n++) await c.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y: y0 - 40 * n }] });
  await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }); await page.waitForTimeout(350);
  check(!(await page.locator('.pm-drawer').count()), 'swiping up on the rundown does not open All apps'); }
await fling(320, 80);
check(!(await onToday()) && !(await page.isVisible('.p-page')), 'swiping left comes back to the apps without opening one');
// Home screens: move a tile to a new screen, swipe to it, group tiles, and undo it all.
const ringOf = app => page.evaluate(a => document.querySelector(`.pm-spacepage .p-app[data-app=${a}]`).dataset.screen, app);
check((await page.locator('.pm-page:not(.pm-today)').count()) === 1 && (await ringOf('notes')) === '0', 'one space of apps to start with, Notes on Home');
await holdOn('.pm-spacepage .p-app[data-app=notes] > i');
check(await page.isVisible('.pm-msheet >> text=Move to a new screen'), 'press and hold on a home tile offers to move it');
await page.click('.pm-send >> text=Move to a new screen'); await settle();
check((await ringOf('notes')) === '1', 'the tile moves to a second screen');
await page.waitForTimeout(3300);
check((await ringOf('notes')) === '1', 'it stays there after a refresh');
await page.click('.p-app[data-app=notes]'); await page.waitForSelector('.p-page');
check(true, 'a tile on the second screen opens its app');
await page.click('.p-back'); await settle();
await holdOn('.pm-spacepage .pm-pin > i');
await page.fill('#pm-gname', 'Travel'); await page.click('.pm-send >> text=Create'); await settle();
check((await page.locator('.pm-group[data-group=Travel]').count()) === 1 && (await page.locator('.pm-page .pm-pin').count()) === 0, 'a new group holds the tile');
await page.click('.pm-group'); await page.waitForSelector('.pm-gsheet .pm-pin');
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'back' }))); await settle();
check(!(await page.isVisible('.pm-gsheet')), 'Back closes a group');
await page.click('.pm-group'); await page.waitForSelector('.pm-gsheet .pm-pin');
await shot('mobile-home-group');
await holdOn('.pm-gsheet .pm-pin');
await page.click('.pm-send >> text=Take out of Travel'); await settle();
check((await page.locator('.pm-group').count()) === 0 && (await page.locator('.pm-page .pm-pin').count()) === 1, 'taking the last app out removes the group');
await holdOn('.pm-spacepage .p-app[data-app=notes] > i');
await page.click('.pm-send >> text=Move to Home'); await settle();
check((await ringOf('notes')) === '0', 'moving the tile back brings it Home');
await holdOn('.pm-spacepage .pm-pin > i');
await page.click('.pm-send >> text=Remove from home screen'); await settle();
check((await page.locator('.pm-pin').count()) === 0, 'press and hold on the home screen takes it off');

// Another app shares a link with Joy: Joy opens with it in the message box, unsent.
await page.evaluate(() => window.pine.shared('https://example.com/article'));
await page.waitForSelector('#joy-input');
await settle();
check((await page.inputValue('#joy-input')) === 'https://example.com/article', 'shared text lands in Joy\'s message box');
check(!sent.some(a => a.type === 'ask' && a.text.includes('example.com')), 'shared text is not sent until the user says so');
await page.fill('#joy-input', '');
await page.click('.p-scrim', { position: { x: 10, y: 10 } }); await settle();

await page.click('.p-app[data-app=phone]'); await page.waitForSelector('.p-keys');
for (const k of ['5', '5', '5', '0', '1']) await page.click(`.p-keys .p-key:text-is("${k}")`);
check((await page.textContent('.p-number')) === '55501', 'dialer keeps digits');
await page.waitForTimeout(3300); // a background refresh must not wipe them
check((await page.textContent('.p-number')) === '55501', 'digits survive refresh');
// Real fingers: the digit goes in as the finger lands, even when the next finger lands
// before this one lifts, or the finger slides off the key (no click comes then).
{
  const cdp = await page.context().newCDPSession(page);
  const at = async k => { const r = await page.locator(`.p-keys .p-key:text-is("${k}")`).boundingBox(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; };
  const [p7, p8, p9] = [await at('7'), await at('8'), await at('9')];
  const touch = (type, points) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points });
  await touch('touchStart', [{ ...p7, id: 1 }]);
  await touch('touchStart', [{ ...p7, id: 1 }, { ...p8, id: 2 }]);
  await touch('touchEnd', [{ ...p8, id: 2 }]);
  await touch('touchEnd', []);
  await touch('touchStart', [{ ...p9, id: 3 }]);
  await touch('touchMove', [{ x: p9.x + 30, y: p9.y + 40, id: 3 }]);
  await touch('touchEnd', []);
  await settle();
  check((await page.textContent('.p-number')) === '55501789', 'overlapping and sliding taps all count, once each');
  const del = await page.locator('.p-key[aria-label=Delete]').boundingBox();
  for (let i = 0; i < 3; i++) { await touch('touchStart', [{ x: del.x + 20, y: del.y + 20, id: 4 }]); await touch('touchEnd', []); }
  await settle();
  check((await page.textContent('.p-number')) === '55501', 'Delete takes one digit per press');
  await cdp.detach();
}
await page.click('.p-call'); await page.waitForSelector('.p-call.end');
check(sent.some(a => a.type === 'dial' && a.number === '55501'), 'dial action carries the number');
await shot('mobile-call');
await page.click('.p-call.end'); await page.waitForSelector('.p-call:not(.end)');
await page.click('.p-back'); await settle();

await page.click('.p-app[data-app=settings]'); await page.waitForSelector('.p-net');
await page.click('.p-net >> text=HomeNet'); await page.waitForSelector('text=Connected');
check(true, 'joined Wi-Fi from Settings');
await shot('mobile-settings');

// My plan (Joy Wireless). Closed until Reach is connected (JOY_WIRELESS=on
// opens it): then it says "coming soon" and offers nothing to buy.
await page.click('.p-back'); await settle();
await page.click('.p-app[data-app=plan]');
await page.waitForSelector('.p-plan-page');
if (!/^(on|1|open|yes)$/i.test(process.env.JOY_WIRELESS || '')) {
  check(await page.isVisible('text=Joy Wireless is coming soon'), 'My plan says Joy Wireless is coming soon');
  check(await page.locator('.p-offer').count() === 0, 'no plans to buy while Joy Wireless is closed');
  await shot('mobile-plan');
} else {
  if (await page.locator('.p-offer').count()) {
    await page.click('.p-offer >> nth=0');
    await page.waitForSelector('.p-plan-name');
    check(sent.some(a => a.type === 'activate' && a.plan), 'activating a plan sends its id');
  }
  check(await page.isVisible('.p-plan-name'), 'My plan shows the active plan');
  await shot('mobile-plan');
  await page.click('.p-plan-page .p-wide:not(.primary)');
  await page.waitForSelector('.p-toast >> text=settings applied');
  check(sent.some(a => a.type === 'setup_carrier'), 'Fix mobile data sends carrier setup');
}
await page.click('.p-back'); await settle();
await page.click('.p-app[data-app=settings]'); await page.waitForSelector('.pm-form');

// Joy / World AI: connect to a stand-in for JoyCreate's gateway (text
// answers only, like the real one) from the Settings form, then ask Joy.
const http = createRequire(import.meta.url)('node:http');
const answers = ['{"tool":"power.battery","args":{}}', 'Battery is at 76%, not charging.'];
let atomAsked = null, mayAct = false, answered = null;
const gateway = http.createServer((req, res) => {
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    const send = (code, v) => { res.writeHead(code, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(v)); };
    if (req.url === '/v1/x402') return send(200, { x402: [] });
    if (req.headers.authorization !== 'Bearer jc_test') return send(401, { error: { message: 'A valid API key is needed. Make one on the API Gateway page in JoyCreate.' } });
    if (req.url === '/v1/atom/tasks' && req.method === 'POST') { atomAsked = JSON.parse(body).request; return send(200, { id: 'run-7', status: 'running' }); }
    if (req.url === '/v1/atom/approvals') return mayAct ? send(200, { approvals: answered ? [] : [{ id: 41, run: 'run-7', request: 'os:email_send', detail: 'Send Sam an email about Friday' }] }) : send(403, { error: { message: "This key can't act for you." } });
    if (req.url === '/v1/atom/approvals/41' && req.method === 'POST') { answered = JSON.parse(body).answer; return send(200, { id: 41, answer: answered }); }
    if (req.url === '/v1/atom/tasks/run-7' && answered) return send(200, { id: 'run-7', status: 'running', summary: 'Sending the email.' });
    if (req.url === '/v1/atom/tasks/run-7') return send(200, { id: 'run-7', status: 'waiting', summary: 'Found the 3pm with Sam.', waiting_on: 'send Sam an email about Friday' });
    if (req.url === '/v1/apps') return send(200, { apps: [{ id: 'jc-flower-bar', name: 'Flower Bar', url: `http://${req.headers.host}/apps/tok/`, about: 'Made in App Builder' }] });
    if (req.url === '/v1/models') return send(200, { data: [{ id: 'joycreate' }, { id: 'joy-ai' }, { id: 'assistant' }] });
    // Only Joy's own questions get the scripted answers: the phone's background
    // calls (the PC link's /v1/phone/jobs) used to take them first on a slow machine.
    if (req.url === '/v1/chat/completions') return send(200, { choices: [{ message: { role: 'assistant', content: answers.shift() || 'ok' } }] });
    send(200, { choices: [{ message: { role: 'assistant', content: 'ok' } }] });
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const addr = `127.0.0.1:${gateway.address().port}`;

check(await page.isVisible('text=Offline assistant'), 'Settings shows Joy is offline');
check(await page.isVisible('.pm-scan'), 'Scan the code is the first way to connect');
check(!(await page.isVisible('#joy-url')), 'the by-hand form waits behind Connect by hand');
await page.click('.pm-hand summary');
await page.fill('#joy-url', addr);
await page.fill('#joy-key', 'wrong');
await page.waitForTimeout(3300); // typed text must survive a background refresh
check((await page.inputValue('#joy-url')) === addr, 'typed address survives refresh');
await page.click('.pm-connect');
await page.waitForSelector('.pm-note >> text=API Gateway page');
check(true, 'a wrong key is explained in words');
check((await page.inputValue('#joy-url')) === addr, 'address kept after a failed connect');
await page.fill('#joy-key', 'jc_test');
await page.click('.pm-connect');
await page.waitForSelector('#pm-status >> text=Connected');
check(!(await page.isVisible('.p-status .p-ai')), 'no World AI badge at the top while connected (only the Offline one shows)');
check((await page.locator('#joy-model option').count()) === 3, 'models offered from the gateway');
await shot('mobile-joy-settings');
await page.click('.p-back'); await settle();
await page.click('.p-ask'); await settle();
await page.fill('#joy-input', "how's my battery?");
await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy >> text=76%');
check(true, 'Joy answers through the gateway and used a phone tool');
await shot('mobile-joy-world');
await page.click('.p-scrim', { position: { x: 10, y: 10 } }); await settle();
// A job for ATOM goes to the PC as a task and shows on the rundown.
await page.click('.p-ask'); await settle();
await page.fill('#joy-input', 'Ask ATOM to reschedule my 3pm with Sam to Friday');
await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.joy >> text=handed that to ATOM');
check(atomAsked === 'reschedule my 3pm with Sam to Friday', 'Joy hands the job to ATOM in the owner\'s words');
await page.click('.p-scrim', { position: { x: 10, y: 10 } }); await settle();
await page.click('.pm-stab[data-tab=today]'); await page.waitForTimeout(320);
await page.waitForSelector('.pm-atom.waiting');
check(await page.isVisible('.pm-atom >> text=Needs your OK') && await page.isVisible('.pm-atom >> text=send Sam an email about Friday'), 'the rundown shows ATOM waiting for the owner\'s OK');
await shot('mobile-rundown-atom');
check(!(await page.isVisible('.pm-atom >> text=Allow >> visible=true')) || !(await page.locator('.pm-atom button:text-is("Allow")').count()), 'a phone that may not answer for the owner sends them to the PC');
// The owner let this phone answer ATOM: the question and Allow / Don't allow show on the rundown.
mayAct = true;
await page.waitForSelector('.pm-atom button:text-is("Allow")', { timeout: 30000 });
check(await page.isVisible('.pm-atom >> text=ATOM wants to send an email: Send Sam an email about Friday') && await page.isVisible('.pm-atom button:text-is("Don\'t allow")'), 'the rundown shows what ATOM wants to do, with Allow and Don\'t allow');
await shot('mobile-rundown-atom-allow');
check(answered === null, 'nothing is answered before the tap');
await page.click('.pm-atom button:text-is("Allow")'); await settle();
check(answered === 'allow' && !(await page.locator('.pm-atom button:text-is("Allow")').count()) && await page.isVisible('.pm-atom.running'), 'Allow tells ATOM to carry on');
await page.click('.pm-atom .pm-send'); await settle();
check((await page.locator('.pm-atom').count()) === 0, 'an ATOM job can be taken off the rundown');
await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(320);
// The "+" beside the dots: add a screen by tapping an app, or start a group, without knowing press-and-hold.
{
  await page.click('.pm-dotadd');
  check(await page.isVisible('.pm-edit >> text=Add a screen') && await page.isVisible('.pm-edit >> text=Make a group') && await page.isVisible('.pm-etip'), 'the + on the bar offers an app, a new screen or a group');
  await shot('mobile-home-edit');
  await page.click('.pm-edit-screen');
  check(await page.isVisible('.pm-pick >> text=Tap the app to put on a new screen'), 'it asks which app goes on the new screen');
  await page.waitForTimeout(3300); // the question survives a background refresh
  check(await page.isVisible('.pm-pick'), 'the question stays up through a refresh');
  // Tap the icon itself: Joy walks around the space and can stand in front of it.
  await page.locator('.pm-page:not(.pm-today) .p-app[data-app=calc]').dispatchEvent('click'); await page.waitForTimeout(400);
  check(Number(await ringOf('calc')) > 0 && !(await page.isVisible('.p-page')) && !(await page.isVisible('.pm-pick')), 'the tapped app lands on a new screen, without opening the app');
  await page.click('.pm-dotadd'); await page.click('.pm-edit-group');
  await page.click('.p-app[data-app=calc]', { force: true }); await settle();
  check(await page.isVisible('.pm-msheet #pm-gname'), 'Make a group leads to naming the group for the tapped app');
  await page.click('.pm-mcancel'); await settle();
  await page.click('.pm-dotadd'); await page.click('.pm-edit-screen'); await page.click('.pm-pickx');
  check(!(await page.isVisible('.pm-pick')), 'Cancel leaves everything as it was');
  // Put it back for the checks that follow.
  await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'home_move', key: 'app:calc', to: -99 }))); await settle();
  check((await ringOf('calc')) === '0', 'moving it back brings it Home again');
}
// Closing Joy with the X must not also open the app tile that was under it.
{
  await page.click('.p-ask'); await settle();
  const x = await page.locator('.p-close').boundingBox();
  await page.touchscreen.tap(x.x + x.width / 2, x.y + x.height / 2);
  await page.waitForTimeout(60);
  await page.touchscreen.tap(x.x + x.width / 2, x.y + x.height / 2); // a second touch while the sheet slides away
  await page.waitForTimeout(700);
  check(!(await page.isVisible('.p-sheet')) && !(await page.isVisible('.p-page')), 'the X closes Joy and nothing under it opens');
  await page.click('.p-ask'); await settle();
  check(await page.isVisible('.p-sheet'), 'Joy opens again straight after');
  // The conversation from before she was closed is still there, until a new chat is started.
  check((await page.locator('.p-chat .p-msg').count()) > 1, 'reopening Joy shows the earlier conversation');
  await page.click('.pm-newchat'); await settle();
  check((await page.locator('.p-chat .p-msg').count()) === 1 && !(await page.locator('.pm-newchat').count()), 'Start a new chat clears it');
  await page.click('.p-close'); await page.waitForTimeout(700);
}
// Joy opened while All apps is up (the "ATOM finished" note does this) comes to the front.
{
  await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
  await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'open_joy' }))); await settle();
  check(await page.isVisible('.p-sheet') && !(await page.locator('.pm-drawer').count()), 'opening Joy closes the All apps drawer instead of hiding behind it');
  await page.click('.p-close'); await page.waitForTimeout(700);
}
// Apps made in JoyCreate's App Builder show up in the Joy Store while connected.
await page.click('.p-app[data-app=store]');
await page.waitForSelector('text=Flower Bar');
check(await page.isVisible('text=Made in JoyCreate'), 'Joy Store lists the apps made in JoyCreate');
await shot('mobile-store-joycreate');
await page.click('.p-back'); await settle();
await page.click('.p-app[data-app=settings]'); await page.waitForSelector('.pm-off');
await page.click('.pm-off');
await page.waitForSelector('#pm-status >> text=Offline assistant');
check(true, 'Turn off goes back to the offline assistant');
gateway.close();

await browser.close();
proc.kill();
