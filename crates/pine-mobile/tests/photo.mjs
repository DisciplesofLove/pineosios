// Drives Photo (editing pictures on the phone). Same harness as apps.mjs.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/photo.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync } from 'node:fs';
import { deflateSync } from 'node:zlib';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

// A w x h PNG: red on the left half, blue on the right.
function png(w, h) {
  const crcT = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = b => { let c = 0xffffffff; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (t, d) => { const len = Buffer.alloc(4); len.writeUInt32BE(d.length); const td = Buffer.concat([Buffer.from(t), d]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([len, td, c]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const o = y * (w * 3 + 1) + 1 + x * 3; if (x < w / 2) raw[o] = 220; else raw[o + 2] = 220; }
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}
const size = f => { const b = readFileSync(f); return [b.readUInt32BE(16), b.readUInt32BE(20)]; };

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
const pics = join(data, 'Files', 'Pictures');
mkdirSync(pics, { recursive: true });
writeFileSync(join(pics, 'Beach.png'), png(120, 80));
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
const settle = () => page.waitForTimeout(250 * slow);
const canvas = () => page.evaluate(() => { const c = document.querySelector('.ph-canvas'); return c ? [c.width, c.height] : null; });
// The color in the middle of the left quarter of the preview.
const pixel = () => page.evaluate(() => { const c = document.querySelector('.ph-canvas'); return [...c.getContext('2d').getImageData(Math.floor(c.width / 4), Math.floor(c.height / 2), 1, 1).data]; });

check(await page.locator('.p-app[data-app=photo]').count() === 0, 'home grid is left as it was');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
await page.fill('#pm-appsearch', 'crop'); await settle();
check(await page.isVisible('.pm-sapp[data-app=photo]'), 'All apps: searching "crop" finds Photo');
await page.click('.pm-sapp[data-app=photo]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.a-file:has-text("Beach.png")') && !(await page.isVisible('[data-pick]')), 'pictures listed; no picker button without a file picker');

await page.click('.a-file:has-text("Beach.png")');
await page.waitForFunction(() => { const c = document.querySelector('.ph-canvas'); return c && c.width === 120; }, null, { timeout: 10000 });
check(JSON.stringify(await canvas()) === '[120,80]', 'the picture is drawn');
const red = await pixel();
check(red[0] > 200 && red[2] < 30, 'in its own colors');
await shot('photo-open');

const tall = await page.locator('.ph-canvas').evaluate(c => c.offsetHeight);
await page.click('[aria-label="Rotate right"]'); await settle();
check(JSON.stringify(await canvas()) === '[80,120]', 'rotate turns it');
check(await page.locator('.ph-canvas').evaluate(c => c.offsetHeight) === tall, 'turning keeps the buttons where they are');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await page.evaluate(() => window.pine.send({ type: 'app_call', method: 'photo.find', args: { query: '' } })); await settle();
check(JSON.stringify(await canvas()) === '[80,120]', 'edits survive a redraw');
await page.click('[aria-label="Crop Square"]'); await settle();
check(await page.locator('[aria-label="Crop Square"]').evaluate(b => b.classList.contains('on')), 'square crop chosen');
// Dragging the frame: it follows the finger (its top edge is the first white row).
const top = () => page.locator('.ph-canvas').evaluate(c => {
  const g = c.getContext('2d'), x = c.width >> 1;
  for (let y = 0; y < c.height; y++) { const d = g.getImageData(x, y, 1, 1).data; if (d[0] > 230 && d[1] > 230 && d[2] > 230) return y; }
  return -1;
});
const scale = await page.locator('.ph-canvas').evaluate(c => { const r = c.getBoundingClientRect(); return Math.min(r.width / c.width, r.height / c.height); });
const top0 = await top();
const cb = await page.locator('.ph-canvas').boundingBox();
await page.mouse.move(cb.x + cb.width / 2, cb.y + cb.height / 2); await page.mouse.down();
await page.mouse.move(cb.x + cb.width / 2, cb.y + cb.height / 2 + 30, { steps: 5 }); await page.mouse.up(); await settle();
const moved = (await top()) - top0;
check(top0 >= 0 && Math.abs(moved - 30 / scale) <= 2, `the crop frame follows the finger (moved ${moved}, finger ${(30 / scale).toFixed(1)})`);
const slider = page.locator('input[aria-label="Light"]');
await slider.evaluate(r => { r.value = 60; r.dispatchEvent(new Event('input', { bubbles: true })); });
const dim = await pixel();
check(Math.max(...dim.slice(0, 3)) < 160, 'less light makes it darker');
await shot('photo-edit');

// Android puts saved pictures in the gallery (LauncherActivity.savePicture); here the test takes them.
await page.evaluate(() => { window.phoneGot = []; window.pineTestPhone = { savePicture: (url, saved, from, replace) => window.phoneGot.push({ png: url.startsWith('data:image/png'), saved, from, replace }) }; });
await page.click('button:text-is("Save a copy")');
await page.waitForFunction(() => document.querySelector('.w-head small') && document.querySelector('.w-head small').textContent.includes('Saved as'), null, { timeout: 10000 });
const copy = join(pics, 'Beach edited.png');
check(existsSync(copy) && JSON.stringify(size(copy)) === '[80,80]', 'saved as a new square copy');
check(JSON.stringify(size(join(pics, 'Beach.png'))) === '[120,80]', 'the original is kept');
check((await page.textContent('.w-head b')) === 'Beach edited.png', 'the copy is open now');
check(JSON.stringify(await page.evaluate(() => window.phoneGot)) === JSON.stringify([{ png: true, saved: 'Pictures/Beach edited.png', from: 'Pictures/Beach.png', replace: false }]), 'the copy is handed to the phone for its gallery');

await page.waitForFunction(() => { const c = document.querySelector('.ph-canvas'); return c && c.width === 80 && c.height === 80; }, null, { timeout: 10000 });
await page.click('[aria-label="Rotate left"]'); await settle();
const before = size(copy);
await page.click('button:text-is("Replace this picture")'); await settle();
await page.waitForTimeout(300);
check(JSON.stringify(size(copy)) === JSON.stringify(before) && await page.isVisible('button:text-is("Tap again to replace Beach edited.png")'), 'replace asks first');
await page.click('button:text-is("Tap again to replace Beach edited.png")'); await settle();
await page.waitForFunction(() => window.phoneGot.length === 2, null, { timeout: 10000 });
check(JSON.stringify(await page.evaluate(() => window.phoneGot[1])) === JSON.stringify({ png: true, saved: 'Pictures/Beach edited.png', from: 'Pictures/Beach edited.png', replace: true }), 'replace is handed to the phone for the original');
check(existsSync(copy) && !existsSync(join(pics, 'Beach edited 2.png')), 'replace writes over the open picture');

await page.fill('#photo-ask', 'write a caption');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'photo.ask').pop();
check(asked && asked.args.text === 'write a caption', 'Ask Joy sends the request');

await browser.close();
proc.kill();
