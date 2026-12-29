// Round 5, "made by you": ask Joy for an app, use it, change it by asking, send it to a
// friend as a code, and keep a job as a skill. A stand-in gateway writes the app's page.
//   node crates/pine-mobile/tests/made.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { writeFileSync, mkdtempSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const http = createRequire(import.meta.url)('node:http');

const [host, shots] = process.argv.slice(2);
const shared = join(mkdtempSync(join(tmpdir(), 'pine-made-')), 'shared.txt');
// The page the "AI" writes: a list of orders kept with joy.save, read back with joy.load.
const app = size => `<!DOCTYPE html><html><head><title>Flower Orders</title><style>body{background:#10141c;color:#fff;font:16px sans-serif}button{min-height:${size}px;font-size:16px}</style></head><body>
<h1>Flower orders</h1><input id="who" placeholder="Who is it for?"><button id="add">Add order</button><ul id="list"></ul>
<script>(async () => { let data = (await joy.load()) || { orders: [] }; const draw = () => { list.innerHTML = ''; for (const o of data.orders) { const li = document.createElement('li'); li.textContent = o; list.appendChild(li); } };
add.onclick = () => { if (!who.value) return; data.orders.push(who.value); who.value = ''; joy.save(data); draw(); }; draw();
try { await fetch('https://example.com/'); document.body.dataset.net = 'open'; } catch (_) { document.body.dataset.net = 'closed'; } })();</script></body></html>`;
const asked = [];
const gateway = http.createServer((req, res) => {
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    if (!req.url.endsWith('/chat/completions')) return res.end(JSON.stringify({ data: [{ id: 'joy-ai' }] }));
    const m = JSON.parse(body).messages; asked.push(m);
    const sys = m[0].content;
    const reply = sys.includes('You build small phone apps') ? 'Here is your app:\n```html\n' + app(48) + '\n```'
      : sys.includes('You change a small phone app') ? app(72)
      : 'I texted Mom that you are on your way.';
    res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: reply } }] }));
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
// Every test's stand-in phone keeps its apps in this folder: ones made here must not crowd the next test's home screen.
const tidy = () => rmSync(join(dir, 'made'), { recursive: true, force: true });
tidy(); process.on('exit', tidy);
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url: `http://127.0.0.1:${gateway.address().port}/v1`, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_TEST_SHARE: shared, PINEOS_TEST_KEEP_JOY: '1' } });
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
const slow = Number(process.env.PINE_TEST_SLOW) || 1;
const settle = () => page.waitForTimeout(300 * slow);
const ask = async text => { if (!(await page.isVisible('#joy-input'))) { await page.click('.p-ask'); await page.waitForSelector('#joy-input'); } await page.fill('#joy-input', text); await page.keyboard.press('Enter'); };
const frame = () => page.frameLocator('.pm-made .pm-mframe');

// 1. Ask for an app: it is written, opened, and works.
await ask('Make me an app that tracks my flower orders');
await page.waitForSelector('.pm-made .pm-mframe', { timeout: 8000 }).catch(async () => { console.log('DBG', (await page.evaluate(() => [!!document.querySelector('.pm-made'), !!document.querySelector('.p-empty'), !!document.querySelector('.p-chat'), document.querySelector('#pine-root').innerText.slice(-600)].join(' | ')))); process.exit(1); });
check(asked.length === 1 && asked[0][1].content === 'Make me an app that tracks my flower orders', 'the request goes to the AI on the PC once');
await frame().locator('#add').waitFor({ timeout: 10000 });
check(await frame().locator('h1').textContent() === 'Flower orders', 'the app Joy wrote is on screen');
await frame().locator('#who').fill('Dana, 12 roses'); await frame().locator('#add').click(); await settle();
check(await frame().locator('#list li').count() === 1, 'the app works: an order is added');
await page.waitForFunction(() => true); await settle();
check(await frame().locator('body').getAttribute('data-net') === 'closed', 'the app cannot reach the internet');
check(await frame().locator('body').evaluate(() => { try { return !parent.document; } catch (_) { return true; } }), 'the app cannot touch the rest of Joy');
await shot('made-app');
await page.waitForTimeout(3600); // a background refresh must not redraw the app
check(await frame().locator('#list li').count() === 1, 'a background refresh leaves the app alone');

// 2. It is on the home screen, and it kept what was typed.
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'back' }))); await settle();
if (await page.isVisible('#joy-input')) { await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'back' }))); await settle(); }
check(await page.locator('.p-app.pm-madeapp[data-app="made-flower-orders"]').count() === 1, 'the app is on the home screen');
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'open', app: 'made-flower-orders' })));
await frame().locator('#list li').first().waitFor({ timeout: 10000 });
check(await frame().locator('#list li').textContent() === 'Dana, 12 roses', 'opened again, the order is still there');

// 3. Change it by asking; what was typed stays, and Undo puts the old page back.
const tall = () => frame().locator('#add').evaluate(b => getComputedStyle(b).minHeight);
check(await tall() === '48px', 'buttons start at their first size');
await page.fill('#pm-mchange', 'make the buttons bigger'); await page.click('.pm-mbar >> text=Change');
await page.waitForFunction(() => document.querySelector('.pm-made .pm-tacts')?.textContent.includes('Undo last change'), null, { timeout: 20000 });
await frame().locator('#list li').first().waitFor({ timeout: 10000 });
check(await tall() === '72px' && await frame().locator('#list li').textContent() === 'Dana, 12 roses', '"make the buttons bigger" changes the app and keeps the order');
check(asked[1][1].content.startsWith('The change: make the buttons bigger') && asked[1][1].content.includes('Flower orders'), 'the change is asked for with the app as it is');
await shot('made-changed');
await page.click('.pm-made >> text=Undo last change'); await settle();
await frame().locator('#add').waitFor({ timeout: 10000 });
check(await tall() === '48px', 'Undo puts the page back');

// 4. Send it to a friend: a code without what the owner typed. Pasted into Joy, it is added only after Yes.
await page.click('.pm-made >> text=Send to a friend'); await settle();
const code = readFileSync(shared, 'utf8');
const inside = Buffer.from(code.slice(code.indexOf('joyapp:') + 7), 'base64').toString();
check(code.includes('paste it into Joy') && inside.includes('Flower Orders') && !inside.includes('Dana'), 'the code holds the app, not the orders');
await page.click('.pm-made >> text=Remove this app'); await settle();
check(await page.locator('.p-app.pm-madeapp').count() === 0, 'Remove takes the app off the phone');
await ask(code);
await page.waitForSelector('.p-chat >> text=Add it to your home screen?', { timeout: 10000 });
check(!(await page.textContent('.p-chat')).includes('joyapp:') && await page.locator('.p-app.pm-madeapp').count() === 0, 'Joy says what it is and asks first; the code is not kept in the chat');
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'confirm', yes: true }))); await settle();
check((await page.textContent('.p-chat')).includes('"Flower Orders" is on your home screen.'), 'after Yes the friend\'s app is added');

// 5. Do a job once, then keep it as a skill; the skill can be sent to a friend too.
await ask('Text Mom I am on my way');
await page.waitForSelector('.p-chat >> text=I texted Mom', { timeout: 15000 });
await ask('Keep that as a skill called heading home');
await page.waitForSelector('.p-chat >> text=Kept. Say "heading home"', { timeout: 10000 });
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'back' }))); await settle();
await page.evaluate(() => window.pineTestSend(JSON.stringify({ type: 'open', app: 'settings' }))); await settle();
const row = page.locator('.pm-routines .pm-place', { hasText: 'heading home' });
check((await row.textContent()).includes('Text Mom I am on my way'), 'the skill is in Settings with what it does');
await row.locator('text=Send to a friend').click(); await settle();
const skill = readFileSync(shared, 'utf8');
check(Buffer.from(skill.slice(skill.indexOf('joyskill:') + 9), 'base64').toString().includes('"say":"heading home"'), 'the skill goes to a friend as a code');

rmSync(join(dir, 'joy.json'), { force: true });
gateway.close();
await browser.close();
proc.kill();
