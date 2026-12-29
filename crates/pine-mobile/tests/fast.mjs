// A fast Joy: the page side of answers said a sentence at a time, the "how
// fast" stopwatch and talking over Joy (bridge.js), with a fake app voice
// standing in for Android's Voice.kt.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/fast.mjs <path to webview_host>
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host] = process.argv.slice(2);
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'] });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];
const voice = [];
let answerAfter = 0; // ms Joy takes to answer

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  sent.push(JSON.parse(json));
  proc.stdin.write(json + '\n');
  const html = await next();
  if (JSON.parse(json).type === 'ask' && answerAfter) await new Promise(r => setTimeout(r, answerAfter));
  await page.evaluate(h => window.pine.render(h), html);
});
await page.exposeFunction('pineVoiceHost', json => { voice.push(JSON.parse(json)); });
let stops = 0;
await page.exposeFunction('pineStopHost', () => { stops++; });
// The fake app can say an answer as it arrives, like the Android app.
const wire = '<script>window.pineTestSend = j => window.pineHost(j); window.pineTestVoice = j => window.pineVoiceHost(j); window.pineTestEarly = true; window.pineTestStop = () => window.pineStopHost();</script>';
const first = await next();
await page.setContent(first.includes('<head>') ? first.replace('<head>', '<head>' + wire) : wire + first);

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(150 * slow);
const ev = e => page.evaluate(x => pineVoice.event(JSON.stringify({ speak: true, wake: false, available: true, over: true, ...x })), e);
const answered = () => page.waitForFunction(() => !document.querySelector('.p-dots') && document.querySelector('.p-msg.you:last-of-type ~ .p-msg.joy, .p-msg.you + .p-msg.joy'));

// A typed question is asked the usual way.
await page.click('.p-ask'); await page.waitForSelector('#joy-input');
await page.fill('#joy-input', 'how is my battery'); await page.keyboard.press('Enter');
await answered(); await settle();
check(sent.find(a => a.type === 'ask').aloud === false, 'a typed question is not marked as spoken');

// A spoken one is marked, so its answer may be said as it arrives.
sent.length = 0; voice.length = 0;
await page.click('.p-mic'); await settle();
await ev({ type: 'listening' });
answerAfter = 2600 * slow;
await ev({ type: 'heard', text: 'what is on my calendar today' });
await page.waitForFunction(() => true); await page.waitForTimeout(100);
check(sent.find(a => a.type === 'ask')?.aloud === true, 'a spoken question is marked as spoken');
// The short "one second" phrase is marked as such, so it never talks over the answer.
await page.waitForFunction(() => true); await page.waitForTimeout(1500 * slow);
const filler = voice.find(c => c.do === 'speak');
check(!filler || filler.fill === true, 'the waiting phrase is marked as a waiting phrase');
// The answer begins while Joy is still working: no more waiting phrases, and the time is noted.
const before = voice.filter(c => c.do === 'speak').length;
await ev({ type: 'stream' });
await ev({ type: 'aloud', fill: false });
await answered(); await settle(); await page.waitForTimeout(300 * slow);
const timed = sent.find(a => a.type === 'timed');
check(timed && timed.wait > 0 && timed.wait < 60000, 'the wait for her voice is reported once: ' + JSON.stringify(timed));
const speaks = voice.filter(c => c.do === 'speak').slice(before);
check(speaks.length === 1 && !speaks[0].fill, 'the whole answer is handed to the voice once, for it to drop what it already said');
await ev({ type: 'aloud', fill: false }); await settle();
check(sent.filter(a => a.type === 'timed').length === 1, 'and not counted twice');
answerAfter = 0;
await ev({ type: 'spoken' }); await settle();

// A job with steps: each one shows as it starts, with one big Stop.
answerAfter = 1500 * slow;
await page.fill('#joy-input', 'how is my battery'); await page.keyboard.press('Enter');
await page.waitForSelector('.p-dots');
await page.evaluate(() => { pine.step('Text Mom "running late"'); pine.step('Start directions to 12 Elm Street'); });
check(await page.locator('.p-steps li').count() === 2 && await page.locator('.p-steps li.done').count() === 1, 'steps are listed as they start, earlier ones ticked');
check(await page.isVisible('.p-stop'), 'a Stop button shows while Joy works');
const box = await page.locator('.p-stop').boundingBox();
check(box && box.height >= 44, 'and it is big enough to hit');
await page.click('.p-stop');
check(stops === 1 && await page.isDisabled('.p-stop'), 'Stop is passed on once');
await answered(); await settle();
check(!(await page.isVisible('.p-steps')), 'the steps give way to the answer');
answerAfter = 0;

// Talking over Joy: she stops, and the page shows listening.
await ev({ type: 'speaking' });
await ev({ type: 'barge' }); await ev({ type: 'listening' }); await settle();
check(await page.isVisible('.p-mic.on'), 'talking over Joy shows her listening');
await ev({ type: 'idle' }); await settle();

// Settings: what was measured, and the switch for talking over her.
await page.evaluate(() => window.pine.send({ type: 'back' })); await settle();
await page.evaluate(() => window.pine.send({ type: 'open', app: 'settings' }));
await page.waitForSelector('.pm-speed');
const speed = await page.textContent('.pm-speed');
check(/Last request: .* to work out/.test(speed) && /Other spoken answers: \d of the last 1 started within two seconds/.test(speed), 'Settings shows how fast Joy was: ' + speed.slice(0, 160));
check(/never what you asked/.test(speed), 'and says only times are kept');
await page.waitForSelector('#joy-over');
check(await page.isChecked('#joy-over'), 'talking over Joy is on to begin with');
voice.length = 0;
await page.click('#joy-over'); await settle();
check(voice.some(c => c.do === 'set' && c.over === false), 'and can be turned off');
await page.click('.pm-speed button'); await settle();
check(/Nothing measured yet/.test(await page.textContent('.pm-speed')), 'the count can be started again');

await browser.close();
proc.kill();
