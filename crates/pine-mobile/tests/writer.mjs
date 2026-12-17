// Drives Writer (Word documents on the phone). Same harness as apps.mjs.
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
writeFileSync(join(data, 'Files', 'Documents', 'Plan.md'), '# Trip plan\nPack the **charger** first.\n- PinePhone case\n- Keyboard\n');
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

// Writer stays off the home grid so the apps placed there keep their spots; it's in All apps.
check(await page.locator('.p-app[data-app=writer]').count() === 0, 'home grid is left as it was');
await page.click('.pm-all'); await page.waitForSelector('.pm-drawer');
check(await page.isVisible('.pm-sapp[data-app=writer]'), 'All apps has Writer first');
await page.fill('#pm-appsearch', 'word'); await settle();
check(await page.isVisible('.pm-sapp[data-app=writer]') && !(await page.isVisible('.pm-nomatch')), 'searching All apps for "word" finds Writer');
await page.fill('#pm-appsearch', 'calcul'); await settle();
check(!(await page.isVisible('.pm-sapp[data-app=writer]')), 'other searches don\'t show Writer');
await page.fill('#pm-appsearch', 'word'); await settle();
await shot('writer-home');
await page.click('.pm-sapp[data-app=writer]'); await page.waitForSelector('.p-page'); await settle();
check(!(await page.isVisible('.pm-drawer')), 'opening it closes All apps');
check(await page.isVisible('.a-file:has-text("Plan")'), 'Documents are listed');
await page.click('.a-file:has-text("Plan")'); await page.waitForSelector('.w-page');
check((await page.textContent('.w-h1')) === 'Trip plan', 'heading shown as a heading');
check((await page.textContent('.w-s[data-b]')) === 'charger', 'bold shown bold');
check(await page.locator('.w-bullet').count() === 2, 'bullets shown');
await shot('writer-doc');

// Change a paragraph; typing survives a refresh.
await page.click('.w-p.w-body'); await page.waitForSelector('#writer-text');
check((await page.inputValue('#writer-text')) === 'Pack the **charger** first.', 'editor shows the marks');
const [tb, done] = await Promise.all([page.locator('#writer-text').boundingBox(), page.locator('.w-edit button:text-is("Done")').boundingBox()]);
check(done.y < tb.y, 'Done sits above the text box, clear of the keyboard');
await page.fill('#writer-text', 'Pack the **charger** and *cable* first.');
await page.evaluate(() => window.pine.send({ type: 'refresh' })); await settle();
check((await page.inputValue('#writer-text')) === 'Pack the **charger** and *cable* first.', 'typing survives a refresh');
await shot('writer-edit');
await page.click('.w-edit button:text-is("Done")'); await page.waitForSelector('.w-s[data-i]');
check((await page.textContent('.w-s[data-i]')) === 'cable', 'italic saved');
check(readFileSync(join(docs, 'Plan.md'), 'utf8').includes('Pack the **charger** and *cable* first.'), 'saved to the file at once');

// Make a bullet a heading.
await page.click('.w-bullet >> nth=0'); await page.waitForSelector('#writer-kind');
await page.selectOption('#writer-kind', 'h2');
await page.click('.w-edit button:text-is("Done")'); await settle();
check(await page.locator('.w-h2').count() === 1 && await page.locator('.w-bullet').count() === 1, 'style changed');
await page.click('[aria-label="Undo"]'); await settle();
check(await page.locator('.w-bullet').count() === 2, 'undo');

// Add text at the end.
await page.click('text=+ Add text'); await page.waitForSelector('#writer-text');
await page.fill('#writer-text', 'See you there.');
await page.click('.w-edit button:text-is("Done")'); await settle();
check((await page.textContent('.w-page')).includes('See you there.'), 'new paragraph added');

// Save as Word.
await page.click('text=Save as Word'); await settle();
check(existsSync(join(docs, 'Trip plan.docx')) || existsSync(join(docs, 'Plan.docx')), 'saved as a .docx');
check((await page.textContent('.w-head small')).startsWith('Word'), 'now editing the Word copy');
await back();
check(await page.isVisible('.a-file:has-text("Plan")'), 'back goes to the list');

// A new document.
await page.click('[aria-label="New document"]'); await page.waitForSelector('#writer-text');
await page.selectOption('#writer-kind', 'title');
await page.fill('#writer-text', 'Letter to Sam');
await page.click('.w-edit button:text-is("Done")'); await settle();
check((await page.textContent('.w-title')) === 'Letter to Sam', 'new document has its title');
check(readdirSync(docs).includes('Letter to Sam.docx'), 'new document named from its first words');
await shot('writer-new');

// Ask Joy about the open document.
await page.fill('#writer-ask', 'make it more formal');
await page.click('.a-form button:text-is("Ask")'); await settle();
const asked = sent.filter(s => s.type === 'app_call' && s.method === 'writer.ask').pop();
check(asked && asked.args.text === 'make it more formal', 'Ask Joy sends the request');
check(await page.isVisible('.p-msg.you:has-text("make it more formal")') || await page.isVisible('text=make it more formal'), 'Joy gets it with the document name');
await shot('writer-ask');

await browser.close();
proc.kill();
