// Joy says when ATOM finishes a job: a short note while Joy is closed, then a
// Done card in Joy's chat (once) with Open, Share and Got it. The PC is asked
// in the background, so a slow PC never holds up the screen.
//   node crates/pine-mobile/tests/atom_done.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { writeFileSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const http = createRequire(import.meta.url)('node:http');

const [host, shots] = process.argv.slice(2);
// A stand-in for JoyCreate's gateway: the job is running the first time the phone asks, done after.
// The price list stays unfinished until Joy is closed (see the background check below).
let priceDone = false;
let asks = 0, started = [], shared = [], gets = [];
// A tiny Word file (stored zip) for Open to fetch.
const crcT = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc32 = b => { let c = 0xFFFFFFFF; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xFFFFFFFF) >>> 0; };
function storedZip(files) {
  const locals = [], centrals = []; let off = 0;
  for (const [name, text] of files) {
    const n = Buffer.from(name), d = Buffer.from(text), crc = crc32(d);
    const h = Buffer.alloc(30); h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt32LE(crc, 14); h.writeUInt32LE(d.length, 18); h.writeUInt32LE(d.length, 22); h.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46); c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt32LE(crc, 16); c.writeUInt32LE(d.length, 20); c.writeUInt32LE(d.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(off, 42);
    locals.push(h, n, d); centrals.push(c, n); off += 30 + n.length + d.length;
  }
  const cd = Buffer.concat(centrals), e = Buffer.alloc(22);
  e.writeUInt32LE(0x06054b50, 0); e.writeUInt16LE(files.length, 8); e.writeUInt16LE(files.length, 10); e.writeUInt32LE(cd.length, 12); e.writeUInt32LE(off, 16);
  return Buffer.concat([...locals, cd, e]);
}
const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"';
const tulipsDocx = storedZip([
  ['[Content_Types].xml', '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'],
  ['_rels/.rels', '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'],
  ['word/document.xml', `<w:document ${W}><w:body><w:p><w:r><w:t>Tulips for spring</w:t></w:r></w:p><w:sectPr/></w:body></w:document>`],
]);

const gateway = http.createServer((req, res) => {
  if (req.url.endsWith('/Menu.docx')) { res.writeHead(404); return res.end('not here'); }
  if (req.url.endsWith('/Hours.docx')) { res.writeHead(502); return res.end('bad gateway'); }
  if (req.url.startsWith('/made/') && req.url.endsWith('.docx')) { res.writeHead(200, { 'Content-Type': 'application/octet-stream' }); return res.end(tulipsDocx); }
  if (req.url.startsWith('/made/') && req.url.endsWith('.png')) { res.writeHead(200, { 'Content-Type': 'image/png' }); return res.end(Buffer.from('PNGLOGO')); }
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    // Joy's model: a job that needs the PC comes back as a pc.do tool call, then a short reply.
    if (req.method === 'POST' && req.url.endsWith('/chat/completions')) {
      const m = JSON.parse(body).messages || [];
      const asked = [...m].reverse().find(x => x.role === 'user');
      // Joy's gateway speaks tools as text: {"tool": ..., "args": ...}, then "[Result of ...]".
      const toolDone = asked && /^\[Result of pc\.do\]/.test(asked.content);
      const wants = m.some(x => x.role === 'user' && /slides for the bakery/.test(x.content));
      if (wants && !toolDone)
        return res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: JSON.stringify({ tool: 'pc.do', args: { job: 'make five slides for the bakery opening' } }) } }] }));
      return res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: toolDone ? "I'm making those on your PC now." : 'Okay!' } }] }));
    }
    if (req.method === 'POST' && req.url.endsWith('/atom/tasks')) { started.push(JSON.parse(body).request); return res.end(JSON.stringify({ id: `run-${started.length}`, status: 'running' })); }
    if (req.method === 'POST' && req.url.endsWith('/v1/share')) { shared.push(JSON.parse(body)); return res.end(JSON.stringify({ id: 'abc', name: 'Flyer.docx', link: 'joyshare-FLYERLINK' })); }
    if (req.method === 'POST' && req.url.endsWith('/v1/share/get')) { gets.push(JSON.parse(body).link); return res.end(JSON.stringify({ id: 's1', status: 'running' })); }
    if (req.url.endsWith('/v1/share/s1')) return res.end(JSON.stringify({ id: 's1', status: 'done', summary: 'Got Tulips.docx (8 KB) with Joy Share.', made: [{ kind: 'document', name: 'Tulips.docx', open: '/made/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Tulips.docx' }] }));
    if (req.url.endsWith('/atom/tasks/run-7')) return res.end(JSON.stringify({ id: 'run-7', status: priceDone ? 'done' : 'running', summary: priceDone ? 'Made the price list.' : '', made: [] }));
    if (req.url.endsWith('/atom/tasks/run-5')) return res.end(JSON.stringify({ id: 'run-5', status: 'done', summary: 'Made the menu.', made: [{ kind: 'document', name: 'Menu.docx', open: '/made/11111111111111111111111111111111/Menu.docx' }] }));
    if (req.url.endsWith('/atom/tasks/run-6')) return res.end(JSON.stringify({ id: 'run-6', status: 'done', summary: 'Made the hours sign.', made: [{ kind: 'document', name: 'Hours.docx', open: '/made/22222222222222222222222222222222/Hours.docx' }] }));
    if (req.url.endsWith('/atom/tasks/run-3')) return res.end(JSON.stringify({ id: 'run-3', status: 'done', summary: 'Made a flyer and a logo for the shop, and a post for tomorrow.', waiting_on: null,
      made: [{ kind: 'document', name: 'Flyer.docx', open: '/made/0123456789abcdef0123456789abcdef/Flyer.docx' }, { kind: 'image', name: 'Logo.png', open: '/made/fedcba9876543210fedcba9876543210/Logo.png' }, { kind: 'post', name: 'Fresh tulips today!', open: null }] }));
    if (req.url.endsWith('/atom/tasks/run-2')) return res.end(JSON.stringify({ id: 'run-2', status: 'done', summary: 'It is 4:30 PM in Tokyo.', waiting_on: null }));
    if (req.url.endsWith('/atom/tasks/run-1')) {
      asks++;
      const answer = asks === 1
        ? { id: 'run-1', status: 'running', summary: 'Writing the page.', waiting_on: null }
        : { id: 'run-1', status: 'done', summary: 'Made the flower shop landing page. Preview: https://flowers.example.com/preview.', waiting_on: null };
      // The first answer is slow, like a PC on a bad connection.
      return setTimeout(() => res.end(JSON.stringify(answer)), asks === 1 ? 4000 : 0);
    }
    res.end('{}');
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
rmSync(join(dir, 'Files'), { recursive: true, force: true });
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url: `http://127.0.0.1:${gateway.address().port}/v1`, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_TEST_KEEP_JOY: '1', PINEOS_FILES: join(dir, 'Files'), JOY_GATEWAY_URL: `http://127.0.0.1:${gateway.address().port}/v1`, JOY_GATEWAY_KEY: 'jc_test' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
let asking = 0; // answers the page is still waiting for
await page.exposeFunction('pineHost', async json => {
  asking++;
  proc.stdin.write(json + '\n');
  const html = await next();
  await page.evaluate(h => window.pine.render(h), html);
  asking--;
});
await page.setContent(await next());
await page.evaluate(() => { window.pineTestSend = j => window.pineHost(j); });
// Give a tap time to be sent, then wait until the app has answered, however long a busy machine takes.
const answered = async ms => { await page.waitForTimeout(ms); for (let i = 0; asking && i < 100; i++) await page.waitForTimeout(100); };
const send = a => page.evaluate(j => window.pineHost(j), JSON.stringify(a));
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png` });
const atomFile = () => JSON.parse(readFileSync(join(dir, 'atom.json'), 'utf8'));

await send({ type: 'ask', text: 'Ask ATOM to make a landing page for the flower shop' });
check(started[0] === 'make a landing page for the flower shop', 'the job goes to ATOM on the PC');
check((await page.textContent('.p-chat')).includes("I'll tell you here when it's done"), 'Joy says it will tell me when it is done');
await send({ type: 'back' });
check(!(await page.isVisible('.p-sheet')), 'Joy closes while ATOM works');
await page.waitForTimeout(300);
check(await page.isVisible('.pm-pc') && await page.locator('.pm-pcline .pm-pcl2').evaluate(p => (p.getAttribute('d') || '').startsWith('M')), 'Joy Space shows a line of light to your PC while ATOM works');
await shot('space-pc-line');

// The phone asks in the background: a slow PC doesn't hold up the screen.
let t0 = Date.now(); await send({ type: 'refresh' }); await send({ type: 'refresh' });
check(Date.now() - t0 < 2000, 'the screen stays quick while the PC is slow to answer');

// Wait for the next check (every 12 seconds) to find the job done, with All apps open.
await send({ type: 'all_apps' });
const noteSel = '.pm-atomnote >> text=ATOM finished: make a landing page for the flower shop';
let note = false;
for (let i = 0; i < 40 && !note; i++) {
  await page.waitForTimeout(700); await send({ type: 'refresh' });
  note = await page.isVisible(noteSel);
}
check(note, 'a note says ATOM finished, over the All apps drawer');
check(!(await page.locator('.pm-pc').count()), 'the PC line goes when the job is done');
const z = await page.evaluate(() => [getComputedStyle(document.querySelector('.pm-atomnote')).zIndex, getComputedStyle(document.querySelector('.pm-drawer')).zIndex].map(Number));
check(z[0] > z[1], 'the note sits above the drawer');
await page.waitForTimeout(400); await shot('mobile-atom-note');
await send({ type: 'back' });
for (let i = 0; i < 4; i++) { await page.waitForTimeout(800); await send({ type: 'refresh' }); }
check(await page.isVisible(noteSel), 'the note stays until Joy is opened');

// The tap is answered when the app has drawn the next screen, which can take a moment on a busy machine.
const until = (f, arg) => page.waitForFunction(f, arg, { timeout: 5000 }).catch(() => {});
await page.click('.pm-atomnote');
await until(() => document.querySelector('.p-sheet') && document.querySelector('.p-chat .p-done') && !document.querySelector('.pm-atomnote'));
check(await page.isVisible('.p-sheet') && !(await page.isVisible('.pm-atomnote')), 'tapping the note opens Joy and the note goes');
const cards = () => page.locator('.p-chat .p-done');
check(await cards().count() === 1 && (await cards().first().locator('b').textContent()) === 'Done: make a landing page for the flower shop', 'Joy\'s chat shows a Done card for the job');
check((await cards().first().textContent()).includes('Made the flower shop landing page'), 'the card says what ATOM said');
const btns = await cards().first().locator('button').allTextContents();
check(JSON.stringify(btns) === JSON.stringify(['Open', 'Share', 'Got it']), 'the card has Open, Share and Got it');
const open = JSON.parse(await cards().first().locator('button >> text=Open').getAttribute('data-send'));
check(open.type === 'link' && open.url === 'https://flowers.example.com/preview', 'Open goes to the link ATOM gave, without the full stop');
await shot('mobile-atom-done');
check(atomFile()[0].told === true, 'the job is marked as told, so a restart does not say it again');

await cards().first().locator('button >> text=Open').click();
await until(() => document.querySelector('.p-chat')?.textContent.includes('Links open on a real phone.'));
check((await page.textContent('.p-chat')).includes('Links open on a real phone.'), 'Open asks the phone to open the link');
for (let i = 0; i < 3; i++) await send({ type: 'refresh' });
check(await cards().count() === 1, 'the Done card is not repeated while Joy is open');
await send({ type: 'back' }); await send({ type: 'open_joy' });
check(await cards().count() === 1, 'the Done card is back when Joy opens again, until Got it');

await cards().first().locator('button >> text=Got it').click(); await answered(250);
check(await cards().count() === 0 && atomFile().length === 0, 'Got it clears the card and the job');
await send({ type: 'back' }); await send({ type: 'open_joy' });
check(await cards().count() === 0, 'a cleared job does not come back');

// A plain answer, not something made: no Share and no "find it on your PC".
await send({ type: 'ask', text: 'Ask ATOM what time it is in Tokyo' });
let plain = false;
for (let i = 0; i < 30 && !plain; i++) { await page.waitForTimeout(700); await send({ type: 'refresh' }); plain = await cards().count() === 1; }
check(plain && (await cards().first().textContent()).includes('It is 4:30 PM in Tokyo.'), 'a plain answer gets a Done card too');
check(JSON.stringify(await cards().first().locator('button').allTextContents()) === '["Got it"]' && !(await cards().first().textContent()).includes('JoyCreate on your PC'), 'a plain answer has only Got it, and no "find it on your PC"');

// What the PC says a job made opens on the phone, from the gateway.
await cards().first().locator('button >> text=Got it').click(); await answered(250);
await send({ type: 'ask', text: 'Ask ATOM to make a flyer, a logo and a post for the shop' });
let made = false;
for (let i = 0; i < 30 && !made; i++) { await page.waitForTimeout(700); await send({ type: 'refresh' }); made = await cards().count() === 1; }
const mbtns = made ? await cards().first().locator('button').allTextContents() : [];
check(JSON.stringify(mbtns) === JSON.stringify(['Open Flyer.docx', 'Open Logo.png', 'Share', 'Got it']), `each made file gets its own Open, then Share and Got it (${JSON.stringify(mbtns)})`);
// What was made came to the phone by itself: saved in Files, no tap needed.
const filesDir = join(dir, 'Files');
const has = (rel, bytes) => { try { return readFileSync(join(filesDir, rel)).equals(bytes) } catch { return false } };
check(has('Documents/Flyer.docx', tulipsDocx) && has('Pictures/Logo.png', Buffer.from('PNGLOGO')), 'the made files are saved on the phone by themselves (Documents, Pictures)');
const flyer = made && JSON.parse(await cards().first().locator('button >> text=Open Flyer.docx').getAttribute('data-send'));
check(flyer && flyer.type === 'open_saved' && flyer.app === 'writer' && flyer.path === 'Documents/Flyer.docx', 'a document opens from the phone in Writer, not from the PC');
const logo = made && JSON.parse(await cards().first().locator('button >> text=Open Logo.png').getAttribute('data-send'));
check(logo && logo.type === 'open_saved' && logo.app === 'files' && logo.path === 'Pictures/Logo.png', 'a picture opens from the phone in Files');
const mtext = made ? await cards().first().textContent() : '';
check(mtext.includes('Made: Flyer.docx (document), Logo.png (image), Fresh tulips today! (post)') && mtext.includes('Posts wait for your OK on the Social page') && !mtext.includes('JoyCreate on your PC.'), 'the card lists what was made, and says where a post waits');
check(mtext.includes('Saved on your phone: Documents/Flyer.docx, Pictures/Logo.png'), 'the card says where on the phone they are');
await shot('mobile-atom-made');

// Share: the ways to share it.
await cards().first().locator('button', { hasText: /^Share$/ }).click(); await answered(300);
const menu = page.locator('.p-done', { hasText: 'How do you want to share it?' });
const menuBtns = await menu.locator('button').allTextContents();
check(JSON.stringify(menuBtns) === JSON.stringify(['Joy Share link', 'Send the file', 'Not now']), `Share offers a Joy Share link and the file itself (no web link on a home address) (${JSON.stringify(menuBtns)})`);
const sendFile = JSON.parse(await menu.locator('button >> text=Send the file').getAttribute('data-send'));
check(sendFile.type === 'send_file' && sendFile.path === 'Documents/Flyer.docx', 'Send the file hands over the copy on the phone');
await shot('mobile-share-menu');
// Joy Share: the PC makes a private link for the made file, and it goes to the share sheet.
await menu.locator('button >> text=Joy Share link').click(); await answered(300);
check(shared.length === 1 && shared[0].open === '/made/0123456789abcdef0123456789abcdef/Flyer.docx' && shared[0].kind === 'document', 'Joy Share asks the PC to share that file');
check((await page.textContent('.p-chat')).includes('joyshare-FLYERLINK'), 'the Joy Share link goes to the share sheet (here, the chat)');
await page.locator('.p-done button >> text=Not now').click(); await answered(250);
check(await page.locator('.p-done', { hasText: 'How do you want to share it?' }).count() === 0, 'Not now closes the share choices');
// Open: from the phone, in Writer.
await cards().first().locator('button >> text=Open Flyer.docx').click();
await page.waitForSelector('.w-page', { timeout: 10000 }).catch(() => {});
check(await page.isVisible('.w-page:has-text("Tulips for spring")'), 'Open shows the saved document in Writer');
await send({ type: 'back' }); await page.waitForTimeout(200);
await send({ type: 'ask', text: 'hi' }); await page.waitForTimeout(300);
await cards().first().locator('button >> text=Got it').click(); await answered(250);

// A Joy Share link someone sent: the PC gets it, then a Done card opens it.
const link = 'joyshare-' + Buffer.from(JSON.stringify({ i: 'a'.repeat(64), n: 'Tulips.docx', s: 8000, k: 'b'.repeat(64), p: [] })).toString('base64url');
await send({ type: 'ask', text: `Dana shared this with you: ${link}` });
check(gets[0] === link, 'a pasted Joy Share link goes to the PC to get');
check((await page.textContent('.p-chat')).includes('Your PC is getting Tulips.docx with Joy Share'), 'Joy says what is coming, by name');
let got = false;
for (let i = 0; i < 30 && !got; i++) { await page.waitForTimeout(700); await send({ type: 'refresh' }); got = await cards().count() === 1; }
const gbtns = got ? await cards().first().locator('button').allTextContents() : [];
check(got && (await cards().first().locator('b').textContent()) === 'Done: get Tulips.docx with Joy Share', 'a Done card says the share arrived');
check(got && (await cards().first().textContent()).includes('Got: Tulips.docx (document)'), 'it says what was got, not made');
check(JSON.stringify(gbtns) === JSON.stringify(['Open', 'Share', 'Got it']), 'it opens like anything made, with no Joy Share button of its own');
const gopen = got && JSON.parse(await cards().first().locator('button >> text=Open').getAttribute('data-send'));
check(gopen && gopen.type === 'open_saved' && gopen.path === 'Documents/Tulips.docx' && has('Documents/Tulips.docx', tulipsDocx), 'what was shared with me is saved on the phone, and Open uses that copy');
await shot('mobile-joyshare-got');
// Open: no Office app, no sign-in: it opens in Writer, saved in Documents.
await cards().first().locator('button >> text=Open').click();
await page.waitForSelector('.w-page', { timeout: 10000 }).catch(() => {});
check(await page.isVisible('.w-page:has-text("Tulips for spring")') && !(await page.isVisible('.p-chat')), 'Open shows the document in Writer, in front of Joy');
await shot('mobile-done-writer');

// A short Joy Share link (tap-to-get) goes to the PC the same way.
await send({ type: 'ask', text: 'Grab this: joy.joymarketplace.io/s/k7Pq2xA9' });
check(gets.includes('https://joy.joymarketplace.io/s/k7Pq2xA9'), 'a short Joy Share link goes to the PC to get, as an https link');

// Just ask Joy: a job that needs the PC goes there without saying "ATOM".
{ const before = started.length;
  await send({ type: 'open_joy' });
  await send({ type: 'ask', text: 'Can you put together slides for the bakery opening?' });
  await page.waitForTimeout(500);
  check(started.length === before + 1 && started[started.length - 1] === 'make five slides for the bakery opening', `Joy hands a PC job to the PC by herself (${JSON.stringify(started.slice(before))})`);
  check(atomFile().some(t => t.request === 'make five slides for the bakery opening'), 'and it shows on the rundown like any PC job');
  check(/making those on your PC/.test(await page.locator('.p-sheet').textContent()), 'Joy says she is doing it on the PC'); }

// A file that can't come: the card says why, in plain words.
const cardOf = t => page.locator('.p-chat .p-done', { hasText: t });
for (const [ask, name] of [['Ask ATOM to make a menu', 'Done: make a menu'], ['Ask ATOM to make an hours sign', 'Done: make an hours sign']]) {
  await send({ type: 'ask', text: ask });
  let seen = false;
  for (let i = 0; i < 30 && !seen; i++) { await page.waitForTimeout(700); await send({ type: 'refresh' }); seen = await cardOf(name).count() === 1; }
  check(seen, `a Done card comes for "${ask}"`);
}
check(!(await cardOf('Done: make a menu').textContent()).includes('Saved on your phone'), 'a file the PC no longer has is not saved');
await cardOf('Done: make a menu').locator('button >> text=Open').click(); await answered(400);
check((await page.textContent('.p-chat')).includes("That file isn't on your PC any more"), 'Open on a file gone from the PC says so');
check(await cardOf('Done: make a menu').locator('button >> text=Open').count() === 0 && (await cardOf('Done: make a menu').textContent()).includes("It isn't on your PC any more."), 'and the card drops Open and says it is gone');
check(atomFile().find(t => t.id === 'run-5')?.gone === true, 'gone is kept, so the card stays that way');
await cardOf('Done: make an hours sign').locator('button >> text=Open').click(); await answered(400);
check((await page.textContent('.p-chat')).includes("I can't reach your PC. Open JoyCreate on your PC, then tap Open again."), 'Open while JoyCreate is closed says to open it');
check(await cardOf('Done: make an hours sign').locator('button >> text=Open').count() === 1, 'and keeps Open for another try');
await shot('mobile-open-trouble');

// Screen off or locked: the page is paused, so the app asks Rust directly, and gets each newly finished job once.
{
  const bus = async (b, params) => { proc.stdin.write(JSON.stringify({ bus: b, params }) + '\n'); return await next(); };
  await send({ type: 'back' }); await page.waitForTimeout(200);
  await send({ type: 'ask', text: 'Ask ATOM to make a price list' }); await send({ type: 'back' });
  // Finished only now: had it finished while Joy was still open, her chat would have said so,
  // and rightly no notification would come (a refresh can land between the two steps above).
  priceDone = true;
  let got = [];
  for (let i = 0; i < 60 && !got.length; i++) { await page.waitForTimeout(700); const r = await bus('joy_ui.atom_alerts', { notify: true }); got = r.result?.finished || []; }
  check(got.length === 1 && /price list/.test(got[0].title), `the background check finds the finished job for a notification (${JSON.stringify(got)})`);
  const again = await bus('joy_ui.atom_alerts', { notify: true });
  check((again.result?.finished || []).length === 0, 'and only once');
  const onScreen = await bus('joy_ui.atom_alerts', { notify: false });
  check(onScreen.status === 'ok' && onScreen.result.finished.length === 0, 'nothing to notify while PineOS is on screen');
}

// Files: a saved document opens in Writer (not "can't show this kind of file").
await send({ type: 'open', app: 'files' }); await page.waitForTimeout(300);
await page.click('.a-file:has-text("Documents")'); await answered(300);
await page.click('.a-file:has-text("Flyer.docx")'); await answered(500);
check(await page.isVisible('.w-page:has-text("Tulips for spring")'), 'Files opens a .docx in Writer');
await shot('mobile-files-docx');

rmSync(join(dir, 'joy.json'), { force: true });
gateway.close();
await browser.close();
proc.kill();
