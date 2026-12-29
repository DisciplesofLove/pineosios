// Autopilot on the phone's screens: off, set up in Settings, on with its card on
// the rundown, and off again. A file stands in for the notification shade.
//   node crates/pine-mobile/tests/autopilot.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { writeFileSync, readFileSync, mkdtempSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const tmp = mkdtempSync(join(tmpdir(), 'pine-autopilot-'));
const notes = join(tmp, 'notes.json');
const shade = items => writeFileSync(notes, JSON.stringify({ enabled: true, items }));
shade([]);
const gateway = createServer((req, res) => {
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    if (req.url.endsWith('/phone/autopilot')) { res.writeHead(200, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ ready: true, number: '+15055550100' })); }
    const ask = body.includes('lend me');
    const text = body.includes('Write the reply') ? 'Let me get back to you on that.' : ask ? '{"do":"ask","why":"about money"}' : '{"do":"reply","text":"Terry is driving. I\'ll pass on your question about Sunday."}';
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(req.url.endsWith('/chat/completions') ? { choices: [{ message: { role: 'assistant', content: text } }] } : {}));
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url: `http://127.0.0.1:${gateway.address().port}/v1`, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_DATA: join(tmp, 'data'), PINEOS_FILES: join(tmp, 'Files'), PINEOS_TEST_NOTES: notes, PINEOS_TEST_KEEP_JOY: '1' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
const first = await next();
const bus = async (bus, params = {}) => { proc.stdin.write(JSON.stringify({ bus, params }) + '\n'); return (await next()).result; };
for (const [name, phone] of [['Mom', '+1 602 555 0100'], ['Sam', '+1 602 555 0177']]) await bus('contacts.add', { name, phone });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => { proc.stdin.write(json + '\n'); const html = await next(); await page.evaluate(h => window.pine.render(h), html); });
await page.setContent(first);
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(300 * slow);
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const act = async a => { await page.evaluate(j => window.pineHost(j), JSON.stringify(a)); await settle(); };

await page.click('.pm-stab[data-tab=today]'); await settle();
check((await page.textContent('.pm-today .pm-pilot')).includes('Joy can answer'), 'off: the rundown offers it quietly');
await page.click('.pm-today .pm-pilot >> text=Set up and turn on'); await settle();
const panel = page.locator('.pm-autopilot');
check(await panel.locator('b >> text=Off').first().isVisible(), 'Settings opens with Autopilot, off');
await page.fill('#pm-ap-name', 'Terry'); await page.fill('#pm-ap-note', 'Driving, back around 5');
await panel.locator('text=Everyone').click(); await settle();
check((await panel.textContent()).includes('✓ Everyone') && await page.inputValue('#pm-ap-note') === 'Driving, back around 5', 'picking who keeps what was typed');
await panel.locator('text=My contacts').click(); await settle();
await panel.locator('text=Let Joy talk to callers').click(); await settle();
check((await panel.textContent()).includes('On, from (505) 555-0100') && (await panel.textContent()).includes('Forward when busy') && await page.inputValue('#pm-ap-note') === 'Driving, back around 5', 'Joy can talk to callers, with the forwarding step');
await panel.scrollIntoViewIfNeeded(); await shot('autopilot-settings');
await panel.locator('text=Text callers instead').scrollIntoViewIfNeeded(); await shot('autopilot-voice');
await panel.locator('.pm-start >> text=1 hour').click(); await settle();
const st = await bus('autopilot.status');
check(st.on && st.name === 'Terry' && st.note === 'Driving, back around 5' && st.who === 'contacts' && st.until > 0, 'turned on for 1 hour with the name and note');

const n = (key, title, text) => ({ key, app: 'Messages', package: 'com.google.android.apps.messaging', category: 'msg', title, text, reply: true, time: Date.now() });
shade([n('a', 'Mom', 'Are you coming Sunday?'), n('b', 'Sam', 'Can you lend me $200?'), n('c', '+1 602 555 0199', 'Is this Terry?')]);
for (let i = 0; i < 40; i++) { const s = await bus('autopilot.status'); if (s.replied === 1 && s.held === 2) break; await page.waitForTimeout(500); }
const sent = () => existsSync(notes + '.sent') ? readFileSync(notes + '.sent', 'utf8').trim().split('\n').map(l => JSON.parse(l)) : [];
const to = key => sent().find(s => s.key === key)?.text || '';
check(to('a').startsWith("This is Joy, Terry's AI assistant. Terry is driving."), 'Mom got an answer that says it is an AI');
check(to('b').includes('That one is for Terry to answer') && !to('c'), 'Sam hears it is for Terry, the stranger is left alone');
await act({ type: 'back' }); await act({ type: 'refresh' });
await page.waitForTimeout(800); await act({ type: 'refresh' });
if (!await page.locator('.pm-today .pm-pilot.on').isVisible()) { await page.click('.pm-stab[data-tab=today]'); await settle(); }
const card = await page.textContent('.pm-today .pm-pilot.on');
check(card.includes('Autopilot is on') && card.includes('Mom') && card.includes('about money'), 'the rundown shows what Joy answered and what she left');
check(await page.locator('.pm-today .pm-dtext').first().inputValue() === 'Let me get back to you on that.', 'what she left has a draft to approve');
await shot('autopilot-rundown');
await page.click('.pm-today .pm-pilot >> text=Answer people I don\'t know too'); await settle();
for (let i = 0; i < 40 && !to('c'); i++) await page.waitForTimeout(500);
check(to('c').startsWith('This is Joy'), 'one tap answers the stranger too');
await page.click('.pm-today .pm-pilot >> text=Turn off'); await settle();
check(!(await bus('autopilot.status')).on, 'one tap turns it off');

await browser.close(); proc.kill(); gateway.close(); rmSync(tmp, { recursive: true, force: true }); rmSync(join(dir, 'joy.json'), { force: true });
