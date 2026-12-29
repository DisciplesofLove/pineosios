// Talking to Joy: the page side of voice (bridge.js), with a fake app voice
// standing in for Android's Voice.kt.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/voice.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'] });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const sent = [];
const voice = [];
let answerAfter = 0; // ms Joy takes to answer

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  sent.push(JSON.parse(json));
  proc.stdin.write(json + '\n');
  const html = await next();
  if (JSON.parse(json).type === 'ask' && answerAfter) await new Promise(r => setTimeout(r, answerAfter));
  await page.evaluate(h => window.pine.render(h), html);
});
await page.exposeFunction('pineVoiceHost', json => { voice.push(JSON.parse(json)); });
// The fake app is in place before bridge.js runs, as the real one is.
const wire = '<script>window.pineTestSend = j => window.pineHost(j); window.pineTestVoice = j => window.pineVoiceHost(j);</script>';
const first = await next();
await page.setContent(first.includes('<head>') ? first.replace('<head>', '<head>' + wire) : wire + first);

const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
// Slower machines (GitHub's runners) set PINE_TEST_SLOW, e.g. 3, to give each step longer.
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(150 * slow);
const ev = e => page.evaluate(x => pineVoice.event(JSON.stringify({ speak: true, wake: false, available: true, ...x })), e);
const last = what => [...voice].reverse().find(c => c.do === what);

// Home: the mic on "Ask Joy anything" opens Joy and listens.
await page.click('.p-ask svg'); await settle();
check(await page.isVisible('.p-sheet'), 'home mic opens Joy');
check(voice.some(c => c.do === 'listen'), 'home mic starts listening');
await ev({ type: 'listening' }); await settle();
check(await page.isVisible('.p-mic.on'), 'mic shows it is listening');
await ev({ type: 'partial', text: 'set a timer' }); await settle();
check((await page.inputValue('#joy-input')) === 'set a timer', 'words show while you talk');
await shot('voice-listening');

// What you say goes to Joy and the answer is spoken.
voice.length = 0;
await ev({ type: 'heard', text: 'set a timer for 10 minutes' });
await page.waitForSelector('.p-msg.you >> text=set a timer for 10 minutes');
const answered = () => page.waitForFunction(() => !document.querySelector('.p-dots') && document.querySelector('.p-msg.you:last-of-type ~ .p-msg.joy, .p-msg.you + .p-msg.joy'));
await answered();
await settle();
check(sent.some(a => a.type === 'ask' && a.text === 'set a timer for 10 minutes'), 'spoken words are asked');
const spoke = last('speak');
check(spoke && /timer/i.test(spoke.text), `Joy's answer is spoken: ${spoke && spoke.text}`);
check(!(await page.isVisible('.p-mic.on')), 'mic is off while Joy talks');
await ev({ type: 'spoken' }); await settle();
check(!voice.some(c => c.do === 'listen'), 'no follow-up listening after a plain answer');

// Calls and texts: Joy says to tap Yes, and never listens for the answer.
voice.length = 0;
await ev({ type: 'heard', text: 'text +15551234 on my way' });
await page.waitForSelector('text=Yes, do it');
await settle();
const sms = last('speak');
check(sms && /Tap Yes on the screen/.test(sms.text), 'confirmation is spoken with "tap Yes"');
await ev({ type: 'spoken' }); await settle();
check(!voice.some(c => c.do === 'listen'), 'no listening for a spoken yes');
check(!sent.some(a => a.type === 'confirm'), 'nothing confirmed without a tap');
await shot('voice-confirm');
await page.click('text=Not now'); await settle();

// Typed questions are not read aloud.
voice.length = 0;
await page.fill('#joy-input', 'what time is it');
await page.press('#joy-input', 'Enter');
await page.waitForSelector('.p-msg.you >> text=what time is it');
await page.waitForFunction(() => !document.querySelector('.p-dots'));
await settle();
check(!voice.some(c => c.do === 'speak'), 'typed questions get text replies only');

// A slow answer: Joy says something short first, says she's still there, and the answer waits for her to finish.
const phrases = await page.evaluate(() => { pineQuick.wait = 200; pineQuick.still = 900; return pineQuick.all; });
const every = Object.values(phrases).flat();
check(every.length >= 98 && new Set(every).size === every.length, `${every.length} quick phrases, all different`);
const spokenNow = () => voice.filter(c => c.do === 'speak').map(c => c.text);
voice.length = 0; answerAfter = 1800 * slow;
await ev({ type: 'heard', text: 'what is 6 times 7' });
await page.waitForTimeout(500);
check(spokenNow().length === 1 && phrases.question.includes(spokenNow()[0]), `a slow answer: she says something at once: ${spokenNow()}`);
await ev({ type: 'speaking' }); await ev({ type: 'spoken' });
check(!voice.some(c => c.do === 'listen' || c.do === 'wake'), 'and keeps waiting for the answer');
await page.waitForTimeout(900);
check(spokenNow().length === 2 && phrases.still.includes(spokenNow()[1]), `then that she is still there: ${spokenNow()[1]}`);
await page.waitForFunction(() => !document.querySelector('.p-dots') && /42/.test(document.querySelector('.p-chat').textContent)); await settle();
check(!spokenNow().some(t => /42/.test(t)), 'the answer does not cut her off');
await ev({ type: 'spoken' }); await settle();
check(/42/.test(spokenNow().at(-1)), `and comes right after: ${spokenNow().at(-1)}`);
await ev({ type: 'spoken' }); await settle();
check(!(await page.textContent('.p-chat')).includes(spokenNow()[0]), 'the phrase is not written in the chat');

// Talking to her again, or typing, ends the waiting words.
voice.length = 0; answerAfter = 700 * slow;
await page.evaluate(() => { pineQuick.wait = 400; });
await ev({ type: 'heard', text: 'what is 5 times 5' }); await page.waitForTimeout(100);
await page.click('.p-mic'); await page.waitForTimeout(700);
check(!spokenNow().some(t => every.includes(t)), 'nothing is said over you when you tap the mic');
await page.waitForFunction(() => !document.querySelector('.p-dots')); await page.waitForTimeout(700 * slow);
await page.evaluate(() => pineVoice.event(JSON.stringify({ type: 'idle' })));
voice.length = 0;
await page.fill('#joy-input', 'what is 8 times 8'); await page.press('#joy-input', 'Enter');
await page.waitForTimeout(600);
check(!voice.some(c => c.do === 'speak'), 'a typed question gets no waiting words');
await page.waitForFunction(() => !document.querySelector('.p-dots')); await settle();
answerAfter = 0; await page.evaluate(() => { pineQuick.wait = 1200; pineQuick.still = 7000; });
const kinds = await page.evaluate(() => ["what's the weather", 'call mom', 'write me a poem', 'any messages?', 'turn on the flashlight', 'my dad is in the hospital', 'thanks', 'remind me at 5'].map(t => pineQuick.kind(t)));
check(kinds.join() === 'lookup,reach,make,mine,task,gentle,,plan', `phrases fit what you said: ${kinds}`);

// Spoken replies off, Hey Joy on.
await page.click('.p-speaker'); await settle();
check(last('set') && last('set').speak === false, 'speaker button turns spoken replies off');
check(!(await page.isVisible('.p-speaker.on')), 'speaker shows off');
await page.click('.p-heyjoy'); await settle();
check(last('set') && last('set').wake === true && voice.some(c => c.do === 'wake'), 'Hey Joy starts quiet listening');
check(await page.isVisible('.p-heyjoy.on'), 'Hey Joy shows on');
await shot('voice-options');
await page.waitForTimeout(3300); // a background refresh must keep the voice buttons
check(await page.isVisible('.p-mic') && await page.isVisible('.p-heyjoy.on'), 'voice buttons survive refresh');

// A mic error is explained in the chat.
await ev({ type: 'error', code: 'mic', message: 'PineOS needs the microphone.' }); await settle();
check(await page.isVisible('.p-msg.joy >> text=PineOS needs the microphone.'), 'errors are explained');

// Opened as the phone's assistant from the home screen.
await page.click('.p-scrim', { position: { x: 20, y: 20 } }); await settle();
voice.length = 0;
await page.evaluate(() => pineVoice.start()); await settle();
check(await page.isVisible('.p-sheet') && voice.some(c => c.do === 'listen'), 'assistant gesture opens Joy listening');

// Settings: choose Joy's voice.
await page.click('.p-scrim', { position: { x: 20, y: 20 } }); await settle();
voice.length = 0;
await page.click('.p-app[data-app=settings]'); await page.waitForSelector('.pm-form');
await settle();
check(voice.some(c => c.do === 'voices'), 'Settings asks the phone for its voices');
await page.evaluate(() => pineVoice.event(JSON.stringify({ type: 'voices', current: '', voices: [
  { id: '', label: 'Joanna (from your PC, like CRM calls)' },
  { id: 'com.google.android.tts/en-us-x-sfg-local', label: 'Google SFG US · most natural' },
] })));
await settle();
check((await page.locator('#joy-voice option').count()) === 2, 'voice picker lists Joanna and the phone voices');
check((await page.inputValue('#joy-voice')) === '', "Joanna is Joy's voice by default");
await shot('voice-picker');
await page.selectOption('#joy-voice', 'com.google.android.tts/en-us-x-sfg-local');
check(voice.some(c => c.do === 'set' && c.voice === 'com.google.android.tts/en-us-x-sfg-local'), 'picking a voice tells the phone');
await page.waitForTimeout(3300);
check((await page.inputValue('#joy-voice')) === 'com.google.android.tts/en-us-x-sfg-local', 'the choice survives refresh');

// Closing Joy: the X, a tap outside, and dragging the sheet down.
await page.click('.p-back'); await settle();
const openJoy = async () => { await page.click('.p-ask span'); await page.waitForSelector('.p-sheet'); await settle(); };
await openJoy();
check(await page.isVisible('.p-close'), 'Joy has a close button');
await shot('joy-close');
await page.click('.p-close'); await page.waitForSelector('.p-sheet', { state: 'detached' });
check(true, 'the X closes Joy');
await openJoy();
await page.mouse.click(195, 40); await page.waitForSelector('.p-sheet', { state: 'detached' });
check(true, 'a tap above the sheet closes Joy');
const cdp = await page.context().newCDPSession(page);
const touch = async (type, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: 195, y }] });
const dragDown = async (from, to) => {
  await touch('touchStart', from);
  for (let y = from; y <= to; y += 20) { await touch('touchMove', y); await page.waitForTimeout(16); }
  await touch('touchEnd', to);
};
await openJoy();
let top = (await page.locator('.p-grab').boundingBox()).y + 2;
await dragDown(top, top + 30); await page.waitForTimeout(300);
check(await page.isVisible('.p-sheet'), 'a small drag springs back');
top = (await page.locator('.p-sheet header h3').boundingBox()).y + 5;
await dragDown(top, top + 300); await page.waitForSelector('.p-sheet', { state: 'detached' });
check(true, 'dragging the sheet down closes Joy');
check(!(await page.isVisible('.pm-drawer, .pm-apps')), 'the drag does not open All apps');

// Joy Space: one tap on the character talks to it right there, no chat box.
if (await page.isVisible('.p-sheet')) { await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(400); }
if (await page.isVisible('.pm-sbot')) {
  voice.length = 0;
  const b = await page.locator('.pm-sbot svg').boundingBox();
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2); await page.waitForTimeout(500);
  check(voice.some(c => c.do === 'listen') && !(await page.isVisible('.p-sheet')), 'one tap on the character listens, without opening the chat box');
  await ev({ type: 'listening' }); await settle();
  check(await page.evaluate(() => document.documentElement.classList.contains('pm-space-listening')), 'the character shows it is listening');
  await ev({ type: 'partial', text: 'what is 6 times' }); await settle();
  check(/6 times/.test(await page.textContent('.pm-sbot .pm-say')), 'your words show in its bubble');
  await shot('voice-space-listening');
  voice.length = 0;
  await ev({ type: 'heard', text: 'what is 6 times 7' }); await page.waitForTimeout(1200);
  const spoken = last('speak');
  check(sent.some(a => a.type === 'ask' && a.quiet && a.text === 'what is 6 times 7') && !(await page.isVisible('.p-sheet')), 'it asks Joy quietly; the chat box stays closed');
  check(spoken && /42/.test(spoken.text) && /42/.test(await page.textContent('.pm-sbot .pm-say')), `it says the answer out loud and in its bubble: ${spoken && spoken.text}`);
  await ev({ type: 'speaking' }); await settle();
  await shot('voice-space-answer');
  await ev({ type: 'spoken' }); await settle();
  check(!(await page.evaluate(() => document.documentElement.classList.contains('pm-space-listening'))) && !(await page.isVisible('.p-sheet')), 'and goes quiet after');
  // Two taps: Joy's box, to type or talk.
  // The answer used Calculator, so the character walks over to it and back: tap once it is back.
  await page.waitForTimeout(400);
  await page.waitForFunction(() => !document.querySelector('.pm-sbot.pm-walking')); await page.waitForTimeout(1700);
  await page.waitForFunction(() => !document.querySelector('.pm-sbot.pm-walking'));
  const b2 = await page.locator('.pm-sbot svg').boundingBox(), x2 = b2.x + b2.width / 2, y2 = b2.y + b2.height / 2;
  await page.mouse.click(x2, y2); await page.waitForTimeout(100); await page.mouse.click(x2, y2);
  await page.waitForSelector('.p-sheet'); await settle();
  check(await page.isVisible('#joy-input'), 'two taps open the chat box to type or talk');
  await page.evaluate(() => window.pine.send({ type: 'back' })); await page.waitForTimeout(400);
} else check(false, 'Joy Space character is on the home screen');

await browser.close();
proc.kill();
