// Drives PDF (reading PDF files on the phone). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/pdf.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

// A small PDF made by hand: one page per entry, [width, height, text].
function makePdf(pages) {
  const objs = [];
  const add = s => { objs.push(s); return objs.length; };
  const font = add('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>');
  const kids = [];
  const pagesId = objs.length + 1 + pages.length * 2;
  for (const [w, h, text] of pages) {
    const body = `0.2 0.4 0.8 rg 40 ${h - 120} ${w - 80} 60 re f 0 g BT /F1 28 Tf 50 ${h - 200} Td (${text}) Tj ET`;
    const c = add(`<< /Length ${body.length} >>\nstream\n${body}\nendstream`);
    kids.push(add(`<< /Type /Page /Parent ${pagesId} 0 R /MediaBox [0 0 ${w} ${h}] /Contents ${c} 0 R /Resources << /Font << /F1 ${font} 0 R >> >> >>`));
  }
  add(`<< /Type /Pages /Kids [${kids.map(k => k + ' 0 R').join(' ')}] /Count ${kids.length} >>`);
  const cat = add(`<< /Type /Catalog /Pages ${pagesId} 0 R >>`);
  let out = '%PDF-1.4\n';
  const at = [];
  objs.forEach((o, i) => { at.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n`; });
  const xref = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n` + at.map(n => String(n).padStart(10, '0') + ' 00000 n \n').join('');
  out += `trailer\n<< /Size ${objs.length + 1} /Root ${cat} 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return out;
}

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
mkdirSync(join(data, 'Files', 'Documents'), { recursive: true });
mkdirSync(join(data, 'Files', 'Downloads'), { recursive: true });
writeFileSync(join(data, 'Files', 'Downloads', 'Lease agreement.pdf'), makePdf([[612, 792, 'Lease agreement'], [792, 612, 'Page two, sideways'], [612, 792, 'Signatures']]));
writeFileSync(join(data, 'Files', 'Documents', 'Broken.pdf'), 'not really a pdf');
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
// How much of a drawn page isn't white: the blue band and the text.
const inked = n => page.evaluate(n => {
  const c = document.querySelectorAll('.pdf-page')[n].querySelector('canvas');
  if (!c) return 0;
  const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
  let k = 0; for (let i = 0; i < d.length; i += 4) if (d[i] < 200) k++;
  return k / (d.length / 4);
}, n);

check(await page.locator('.p-app[data-app=pdf]').count() === 0, 'home grid is left as it was');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.fill('#pm-appsearch', 'acrobat'); await settle();
check(await page.isVisible('.pm-sapp[data-app=pdf]') && !(await page.isVisible('.pm-sapp[data-app=sheets]')), 'All apps: searching "acrobat" finds PDF');
await page.click('.pm-sapp[data-app=pdf]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.a-file:has-text("Lease agreement")') && await page.isVisible('.a-file:has-text("Broken")'), 'PDFs in Downloads and Documents are listed');
await shot('pdf-list');

await page.click('.a-file:has-text("Lease agreement")');
await page.waitForSelector('.pdf-page canvas', { timeout: 20000 });
check((await page.locator('.pdf-page').count()) === 3, 'every page has its place');
check((await page.textContent('.pdf-count')) === 'Page 1 of 3', 'page counter');
check(await inked(0) > 0.02, 'page 1 is drawn');
const [w0, h0] = await page.locator('.pdf-page').first().evaluate(p => [p.offsetWidth, p.offsetHeight]);
const view = await page.locator('.pdf-view').evaluate(v => v.clientWidth);
check(w0 <= view && w0 > view - 20 && Math.abs(h0 / w0 - 792 / 612) < 0.02, 'page fits the screen width, right shape');
await shot('pdf-page');
await page.locator('.pdf-page').nth(1).evaluate(p => p.scrollIntoView({ block: 'start' }));
await page.waitForFunction(() => document.querySelectorAll('.pdf-page')[1].querySelector('canvas'), null, { timeout: 10000 });
const [w1, h1] = await page.locator('.pdf-page').nth(1).evaluate(p => [p.offsetWidth, p.offsetHeight]);
check(Math.abs(h1 / w1 - 612 / 792) < 0.02, 'a sideways page keeps its own shape');
check(await inked(1) > 0.02, 'page 2 is drawn as it scrolls in');
await page.waitForTimeout(300);
check((await page.textContent('.pdf-count')) === 'Page 2 of 3', 'the counter follows the scrolling');

// A background refresh redraws the screen; the drawn pages stay.
await page.evaluate(() => { window.firstCanvas = document.querySelector('.pdf-page canvas'); });
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'pdf.find', args: { query: '' } })); await settle();
check(await page.evaluate(() => document.querySelector('.pdf-page canvas') === window.firstCanvas), 'redraws keep the drawn pages');

await page.click('button[aria-label="Zoom in"]'); await settle();
check((await page.textContent('.pdf-zoom')) === '125%', 'zoom in');
await page.waitForFunction(() => { const p = document.querySelector('.pdf-page'); return p.dataset.drawn && p.offsetWidth > document.querySelector('.pdf-view').clientWidth; }, null, { timeout: 10000 });
check(await page.locator('.pdf-view').evaluate(v => v.scrollWidth > v.clientWidth), 'zoomed pages scroll sideways');
await page.click('.pdf-zoom'); await settle();
check((await page.textContent('.pdf-zoom')) === '100%', 'tapping the zoom goes back to fit');

await page.fill('#pdf-ask', 'when is rent due?');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'pdf.ask').pop();
check(asked && asked.args.text === 'when is rent due?' && await page.isVisible('text=when is rent due?'), 'Ask Joy sends the question');

// Back in the list: a file that isn't a PDF says so instead of hanging.
await page.evaluate(() => window.pine.send({ type: 'back' })); await settle();
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'pdf.back', args: {} })); await settle();
await page.evaluate(() => window.pine.send({ type: 'open', app: 'pdf' })); await page.waitForSelector('.a-file:has-text("Broken")');
await page.click('.a-file:has-text("Broken")');
await page.waitForSelector('.pdf-msg:has-text("isn\'t a PDF")', { timeout: 10000 });
check(true, 'a file that isn\'t a PDF says so');
check(sent.filter(s => s.type === 'blob' && s.what === 'pdfjs').length === 1, 'pdf.js is handed over once');

// "Open a PDF from your phone": the app's file picker hands over a copy (here, the test does).
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'pdf.back', args: {} })); await settle();
check(!(await page.isVisible('[data-pick]')), 'no picker button without a file picker');
const picked = join(data, 'cache', 'pine-picked');
mkdirSync(picked, { recursive: true });
await page.exposeFunction('pickHost', app => {
  writeFileSync(join(picked, 'p1'), makePdf([[612, 792, 'Power bill'], [612, 792, 'Page 2'], [612, 792, 'Page 3']]));
  return JSON.stringify({ type: 'app_call', method: app + '.import', args: { from: join(picked, 'p1'), name: 'Power bill.pdf' } });
});
await page.evaluate(() => { window.pineTestPick = app => window.pickHost(app).then(j => window.pine.send(JSON.parse(j))); });
await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'pdf.find', args: { query: 'lease', ui: true } })); await settle();
check(await page.isVisible('[data-pick=pdf]:has-text("from your phone")'), 'Open a PDF from your phone');
await page.click('[data-pick=pdf]');
await page.waitForSelector('.pdf-page canvas', { timeout: 20000 });
check((await page.textContent('.w-head b')) === 'Power bill' && existsSync(join(data, 'Files', 'Documents', 'Power bill.pdf')), 'the picked PDF is saved in Documents and opens');
await page.evaluate(() => document.querySelector('.p-page-body').scrollTop = 600); await settle();
const head = await page.locator('.pdf-head').boundingBox(), body = await page.locator('.p-page-body').boundingBox();
check(Math.abs(head.y - body.y) < 6 && await page.evaluate(() => document.querySelector('.p-page-body').scrollTop) > 300, 'the zoom buttons stay at the top while scrolling');

// The app can send a screen by itself (back from the file picker) while data is on its way.
const stray = await page.evaluate(async () => {
  const real = window.pineTestSend;
  window.pineTestSend = () => true;   // the ask goes out; the answers come below
  const got = window.pine.blob({ what: 'pdfjs' });
  window.pine.render('<div class="stray-screen">screen</div>');
  window.pine.render('\u0001{"text":"data"}');
  window.pineTestSend = real;
  const v = await got;
  return [v.text, !!document.querySelector('.stray-screen')];
});
check(stray[0] === 'data' && stray[1], 'a screen sent while data is on its way is drawn, and the data still arrives');

await browser.close();
proc.kill();
