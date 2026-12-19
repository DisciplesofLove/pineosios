// Every AI call the phone makes gets a signed, content-addressed receipt
// (crates/pine-receipts), in JoyCreate's format: Joy through the PC, the
// phone's own AI and Joy's voice. Settings > Receipts shows them.
//   node crates/pine-mobile/tests/receipts.mjs <path to webview_host> [screenshot dir]
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';
import { createHash } from 'node:crypto';
import { writeFileSync, mkdirSync, rmSync, readdirSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const http = createRequire(import.meta.url)('node:http');

const [host, shots] = process.argv.slice(2);
const sha = b => createHash('sha256').update(b).digest('hex');
// A stand-in for JoyCreate's gateway that says which model answered and the tokens it used.
const bodies = [];
const gateway = http.createServer((req, res) => {
  let body = '';
  req.on('data', c => body += c);
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    if (req.method === 'POST' && req.url.endsWith('/chat/completions')) {
      bodies.push(body);
      return res.end(JSON.stringify({ model: 'claude-opus-5-5', usage: { prompt_tokens: 812, completion_tokens: 9 },
        choices: [{ message: { role: 'assistant', content: 'Tulips like cool nights.' } }] }));
    }
    res.end('{}');
  });
});
await new Promise(r => gateway.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${gateway.address().port}/v1`;
const dir = join(tmpdir(), 'pine-webview-host'); mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, 'joy.json'), JSON.stringify({ url, key: 'jc_test', model: 'joy-ai' }));
const proc = spawn(host, [], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, PINEOS_TEST_KEEP_JOY: '1', JOY_GATEWAY_URL: url, JOY_GATEWAY_KEY: 'jc_test' } });
const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
const next = async () => JSON.parse((await lines.next()).value);
let queue = Promise.resolve();
const talk = line => (queue = queue.then(async () => { proc.stdin.write(line + '\n'); return next(); }));
const bus = async (call, params) => talk(JSON.stringify({ bus: call, params }));

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true });
page.on('pageerror', e => { console.error('page error:', e); process.exitCode = 1; });
await page.exposeFunction('pineHost', async json => {
  const html = await talk(json);
  await page.evaluate(h => window.pine.render(h), html);
});
await page.setContent(await next());
const send = a => page.evaluate(j => window.pineHost(j), JSON.stringify(a));
const check = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const shot = async name => shots && page.screenshot({ path: `${shots}/${name}.png`, fullPage: true });
const ok = r => (r && r.ok !== false ? (r.result ?? r.value ?? r.data ?? r) : null);

// Start from no receipts (the host keeps its data folder between runs).
const old = ok(await bus('receipts.status', {}))?.folder;
if (old) rmSync(old, { recursive: true, force: true });

await send({ type: 'ask', text: 'when should I plant tulips?' });
check((await page.textContent('.p-chat')).includes('Tulips like cool nights.'), 'Joy answers through the PC');
check(bodies.length === 1, 'the PC got one chat call');

let list = ok(await bus('receipts.list', { limit: 5 }));
const r = list?.[0]?.receipt;
check(Array.isArray(list) && list.length === 1, 'that call left exactly one receipt');
check(r?.type === 'inference-receipt' && r?.v === 1 && r?.model?.id === 'claude-opus-5-5' && r?.run?.requested === 'joy-ai', 'it is an inference-receipt naming the model that answered and the one asked for');
check(r?.prompt?.hash === sha(bodies[0]), 'its prompt fingerprint is of the exact request the PC got');
check(r?.output?.hash === sha('Tulips like cool nights.'), 'its output fingerprint is of the answer');
check(r?.run?.in === 812 && r?.run?.out === 9 && r?.run?.device === 'remote' && r?.run?.provider === 'JoyCreate', 'it has the tokens, where it ran and how it was reached');
check(/^bafyrei[a-z2-7]{52}$/.test(list?.[0]?.cid || ''), 'it is named by a dag-cbor CIDv1');
check(!JSON.stringify(list).includes('tulips'), 'no words of the question or the answer are kept');
const got = ok(await bus('receipts.get', { cid: list?.[0]?.cid }));
check(got?.check?.cid_matches && got?.check?.issuer_signed && got?.receipt?.sig?.alg === 'eip191', "it is signed by this phone's receipt key and matches its CID");

// Joy's voice, recorded by the native app the way Voice.kt and Voice.swift do.
const v = ok(await bus('receipts.record', { provider: 'JoyCreate', model: 'joy-voice', kind: 'speech', prompt_sha256: sha('{"input":"Hi","model":"joy-voice"}'), output_sha256: sha('mp3'), ms: 700 }));
check(/^bafy/.test(v?.cid || ''), "Joy's voice gets a receipt too");
const folder = ok(await bus('receipts.status', {}))?.folder;
const kept = readdirSync(folder).filter(f => f.endsWith('.jsonl') && /^\d/.test(f));
const text = kept.map(f => readFileSync(join(folder, f), 'utf8')).join('');
check(text.trim().split('\n').length === 2 && text.length < 2048, `two receipts kept, one small line each (${text.length} bytes)`);

await send({ type: 'back' });
await send({ type: 'open', app: 'settings' }); await page.waitForSelector('.pm-receipts');
const panel = await page.textContent('.pm-receipts');
check(panel.includes('2 kept') && panel.includes('claude-opus-5-5') && panel.includes('through your PC'), 'Settings > Receipts shows them');
await page.locator('.pm-receipts').scrollIntoViewIfNeeded();
if (shots) await page.locator('.pm-receipts').screenshot({ path: `${shots}/settings-receipts.png` });

await browser.close(); proc.kill(); gateway.close();
