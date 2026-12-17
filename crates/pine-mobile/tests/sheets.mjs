// Drives Sheets (Excel and CSV on the phone). Same harness as apps.mjs.
// Drives the built-in apps in Chromium the way a user would on a phone,
// with the webview_host example standing in for the Android/iOS app.
//   cargo build -p pine-mobile --example webview_host
//   node crates/pine-mobile/tests/apps.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');

const [host, shots] = process.argv.slice(2);
const data = mkdtempSync(join(tmpdir(), 'pine-apps-'));
mkdirSync(join(data, 'Files', 'Documents'), { recursive: true });
writeFileSync(join(data, 'Files', 'Documents', 'Budget.csv'), 'Item,Cost\nRent,1200\nFood,300\n');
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
const back = async () => { await page.click('.p-back'); await settle(); };
const open = async app => { await page.click(`.p-app[data-app=${app}]`); await page.waitForSelector('.p-page'); await settle(); };



const { existsSync, readFileSync, readdirSync } = await import('node:fs');
const docs = join(data, 'Files', 'Documents');
const cell = (c, r) => page.locator('.s-grid tbody tr').nth(r - 1).locator('td').nth(c).locator('button');

check(await page.locator('.p-app[data-app=sheets]').count() === 0, 'home grid is left as it was');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
check(await page.isVisible('.pm-sapp[data-app=sheets]'), 'All apps has Sheets');
await page.fill('#pm-appsearch', 'excel'); await settle();
check(await page.isVisible('.pm-sapp[data-app=sheets]') && !(await page.isVisible('.pm-sapp[data-app=writer]')), 'searching "excel" finds Sheets only');
await page.click('.pm-sapp[data-app=sheets]'); await page.waitForSelector('.p-page'); await settle();
check(await page.isVisible('.a-file:has-text("Budget")'), 'spreadsheets are listed');
await page.click('.a-file:has-text("Budget")'); await page.waitForSelector('.s-grid');
check((await cell(0, 1).textContent()) === 'Item' && (await cell(1, 2).textContent()) === '1200', 'grid shows the cells');
check(await cell(1, 2).evaluate(b => b.classList.contains('num')), 'numbers line up on the right');
await shot('sheets-grid');

// Change a cell in the CSV; it's saved at once.
await cell(1, 2).click(); await page.waitForSelector('#sheets-input');
check((await page.textContent('.s-ref')) === 'B2' && (await page.inputValue('#sheets-input')) === '1200', 'tapping a cell opens it for typing');
const [bar, grid] = await Promise.all([page.locator('.s-bar').boundingBox(), page.locator('.s-grid').boundingBox()]);
check(bar.y < grid.y, 'the typing bar sits above the grid, clear of the keyboard');
await page.fill('#sheets-input', '1250');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check((await page.inputValue('#sheets-input')) === '1250', 'typing survives a refresh');
await page.click('.s-bar button:text-is("Done")'); await settle();
check((await cell(1, 2).textContent()) === '1250', 'cell changed');
check(readFileSync(join(docs, 'Budget.csv'), 'utf8').includes('Rent,1250'), 'saved to the CSV at once');

// As Excel, formulas work.
await page.click('text=Save as Excel'); await settle();
check(existsSync(join(docs, 'Budget.xlsx')) && (await page.textContent('.w-head small')).startsWith('Excel'), 'saved as .xlsx');
await cell(1, 4).click(); await page.waitForSelector('#sheets-input');
await page.fill('#sheets-input', '=SUM(B2:B3)');
await page.press('#sheets-input', 'Enter'); await settle();
check((await cell(1, 4).textContent()) === '1550', 'a formula is worked out');
await cell(1, 3).click(); await page.waitForSelector('#sheets-input');
await page.fill('#sheets-input', '350'); await page.click('.s-bar button:text-is("Done")'); await settle();
check((await cell(1, 4).textContent()) === '1600', 'the total follows the cells it reads');
await shot('sheets-formula');
await page.click('[aria-label="Undo"]'); await settle();
check((await cell(1, 4).textContent()) === '1550', 'undo');

// Tabs.
await page.click('[aria-label="New sheet"]'); await settle();
check(await page.isVisible('.s-tabs .a-chip.on:has-text("Sheet2")'), 'a new sheet opens');
await page.click('.s-tabs .a-chip:has-text("Budget")'); await settle();
check((await cell(1, 4).textContent()) === '1550', 'back to the first sheet');
await back();
check(await page.isVisible('.a-file:has-text("Budget")'), 'back goes to the list');

// A new spreadsheet starts with A1 ready to type.
await page.click('[aria-label="New spreadsheet"]'); await page.waitForSelector('#sheets-input');
check((await page.textContent('.s-ref')) === 'A1', 'new spreadsheet, A1 ready');
await page.fill('#sheets-input', 'Groceries'); await page.click('.s-bar button:text-is("Done")'); await settle();
check((await cell(0, 1).textContent()) === 'Groceries' && readdirSync(docs).some(f => f.startsWith('Untitled') && f.endsWith('.xlsx')), 'new spreadsheet saved as .xlsx');
await shot('sheets-new');

await page.fill('#sheets-ask', 'add a total row');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'sheets.ask').pop();
check(asked && asked.args.text === 'add a total row' && await page.isVisible('text=add a total row'), 'Ask Joy sends the request');

await browser.close();
proc.kill();
