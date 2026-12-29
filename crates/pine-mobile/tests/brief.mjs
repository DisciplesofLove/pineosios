// The rundown's daily brief: counts per app and sorting each item (mine / not important).
// A file stands in for the phone's notification shade (PINEOS_TEST_NOTES).
//   node crates/pine-mobile/tests/brief.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { writeFileSync, mkdtempSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const notes = join(mkdtempSync(join(tmpdir(), 'pine-brief-')), 'notes.json');
const n = (key, app, pkg, title, text, category = 'msg', reply = category === 'msg') => ({ key, app, package: pkg, title, text, category, reply });
writeFileSync(notes, JSON.stringify({ enabled: true, items: [
  n('t1', 'Telegram', 'org.telegram.messenger', 'Dana', 'Are we still on for Friday?'),
  n('t2', 'Telegram', 'org.telegram.messenger', 'Flower group', 'New photos from the market'),
  n('f1', 'Messenger', 'com.facebook.orca', 'Sam', 'Call me when you can'),
  n('g1', 'Gmail', 'com.google.android.gm', 'Invoice 1042', 'Your invoice is ready', 'email'),
  n('s1', 'Messages', 'com.samsung.android.messaging', 'Mom', 'Dinner Sunday?'),
  n('p1', 'Shop', 'com.example.shop', '50% off today', 'Sale ends tonight', 'promo'),
] }));
// A stand-in for JoyCreate's gateway: Joy writes with the owner's own AI.
const http = createRequire(import.meta.url)('node:http');
const asked = [];
const gateway = http.createServer((req, res) => {
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    if (!req.url.endsWith('/chat/completions')) return res.end('{}');
    const m = JSON.parse(body).messages; asked.push(m);
    const reply = m[0].content.includes('Write the reply') ? 'Yes, Sunday works. See you then!' : 'Your invoice 1042 is ready. Nothing to do unless you want to check it.';
    res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: reply } }] }));
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url: `http://127.0.0.1:${gateway.address().port}/v1`, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_TEST_NOTES: notes, PINEOS_TEST_KEEP_JOY: '1' } });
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

// The home screen keeps its apps: one notification shows, the rest are a tap away on the rundown.
{
  const seen = await page.$$eval('.p-notes .p-note', els => els.filter(e => e.offsetHeight > 0).length);
  const apps = await page.$$eval('.pm-page:not(.pm-today) .p-app', els => els.filter(e => { const r = e.getBoundingClientRect(), p = e.closest('.p-apps').getBoundingClientRect(); return r.height > 0 && r.bottom <= p.bottom + 1; }).length);
  check(seen === 1 && (await page.textContent('.pm-morenotes')).startsWith('+') && apps >= 8, `home shows one notification and still ${apps} apps`);
  await shot('mobile-home-notes');
  await page.click('.pm-morenotes'); await page.waitForTimeout(350);
  check(await page.evaluate(() => document.querySelector('#pine-root').classList.contains('pm-on-today')), 'the "more" pill opens the rundown');
  await page.click('.pm-stab[data-tab=space]'); await page.waitForTimeout(350);
}
await page.click('.pm-stab[data-tab=today]'); await page.waitForTimeout(350);
const chips = () => page.$$eval('.pm-today .pm-chip', els => els.map(e => e.textContent.trim()));
check((await chips())[0] === '2 Telegram' && (await chips()).includes('1 Messenger') && (await chips()).includes('1 Gmail'), 'counts per app, busiest first');
check((await page.textContent('.pm-today .pm-tsum')).includes('5 need you, 1 can wait'), 'the summary says how many need me and how many can wait');
check(await page.isVisible('.pm-today h4 >> text=Needs you') && (await page.locator('.pm-today .pm-tcard >> text=I\'ll handle it').count()) === 5, 'Joy puts what needs me on top, each still mine to sort');
check((await page.textContent('.pm-today .pm-rest')).includes('1 can wait: 1 from Shop.') && !(await page.locator('.pm-today .pm-tcard b:text-is("50% off today")').count()), 'the rest is one line');
check(await page.isVisible('.pm-today .pm-ahead >> text=Want replies ready and waiting?'), 'Joy asks before she writes replies ahead');
await page.click('.pm-today .pm-rest >> text=Show them'); await settle();
check(await page.locator('.pm-today .pm-tcard b:text-is("50% off today")').isVisible(), 'Show them unfolds the rest');
await shot('mobile-brief-sort');

const card = who => page.locator('.pm-today .pm-tcard', { has: page.locator(`b:text-is("${who}")`) });
await card('Dana').locator('text=I\'ll handle it').click(); await settle();
check(await page.isVisible('.pm-today h4 >> text=For you') && await card('Dana').locator('.pm-joy >> text=Reply with Joy').isVisible(), 'an item I take moves to For you with Joy ready to help');
await card('50% off today').locator('text=Not important').click(); await settle();
await card('Flower group').locator('text=Not important').click(); await settle();
check(await page.isVisible('.pm-today h4 >> text=Not important (2)') && (await page.textContent('.pm-today .pm-tsum')).includes('3 need you, 1 for you, 2 not important'), 'not important items fold away and the summary follows');
check((await chips())[0] === '1 Telegram' && !(await chips()).some(c => c.includes('Shop')), 'not important items leave the counts');
await shot('mobile-brief-sorted');
await page.locator('.pm-skip .pm-srow', { hasText: 'Flower group' }).locator('text=Put back').click(); await settle();
check(await page.isVisible('.pm-today h4 >> text=Not important (1)') && await card('Flower group').locator('text=I\'ll handle it').isVisible(), 'Put back returns an item to be sorted');
await page.click('.pm-skip >> text=Clear them from my phone'); await settle();
check(!(await page.isVisible('.pm-today h4 >> text=Not important')), 'Clear removes the not important list');

// Joy handles it: Joy writes the reply, the owner approves (and can change) it, then it is sent.
check(asked.length === 0, 'nothing goes to the PC until an item is handed to Joy');
await card('Mom').locator('text=Joy handles it').click();
await page.waitForSelector('.pm-today .pm-dtext', { timeout: 15000 });
check(await page.isVisible('.pm-today h4 >> text=Joy is handling') && (await page.inputValue('.pm-today .pm-dtext')) === 'Yes, Sunday works. See you then!', 'Joy writes a reply for a message handed to it');
check(asked.length === 1 && asked[0][1].content.includes('Dinner Sunday?') && !JSON.stringify(asked).includes('Call me when you can'), 'only that one message went to the PC');
await shot('mobile-brief-joy');
await page.fill('.pm-today .pm-dtext', 'Yes, Sunday works. I will bring dessert.');
await page.waitForTimeout(3400); // a background refresh must not undo the change
check((await page.inputValue('.pm-today .pm-dtext')) === 'Yes, Sunday works. I will bring dessert.', 'my change to the reply survives a refresh');
check(!(() => { try { readFileSync(notes + '.sent'); return true; } catch (_) { return false; } })(), 'nothing is sent before I approve');
await page.click('.pm-today >> text=Approve and send'); await settle();
const went = JSON.parse(readFileSync(notes + '.sent', 'utf8'));
check(went.key === 's1' && went.text === 'Yes, Sunday works. I will bring dessert.' && await page.isVisible('text=Reply sent to Mom'), 'Approve sends my version of the reply');
check(await card('Mom').locator('text=Sent: Yes, Sunday works. I will bring dessert.').isVisible(), 'the card shows what was sent');
// Something that can't be answered from a notification gets Joy's short take instead.
await card('Invoice 1042').locator('text=Joy handles it').click();
await page.waitForSelector('.pm-today .pm-dnote >> text=Nothing to do unless', { timeout: 15000 });
check(!(await card('Invoice 1042').locator('text=Approve and send').count()), 'an email gets Joy\'s take, with nothing to send');

rmSync(join(dir, 'joy.json'), { force: true });
gateway.close();
await browser.close();
proc.kill();
