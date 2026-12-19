# Inference receipts on the phone

Every AI call the phone makes leaves a signed, content-addressed receipt, in the
same format as JoyCreate (`joycreate-rust` crate `joy-receipts`) and the Electron
app (Create, `ipld_receipt_service.ts`). Code: `crates/pine-receipts`.

| Call | Where it is caught | `run.provider` | `run.device` |
|---|---|---|---|
| Joy through JoyCreate (PC or cloud), drafts, agent steps | `pine-agent/src/remote.rs` `chat()` | `JoyCreate` | `remote` |
| Any other OpenAI-style service (`PINEOS_AI_URL`) | same | `OpenAiCompatible` | `remote` |
| The phone's own AI (`ai.ask`) | `pine-agent/src/fallback.rs` | `MediaPipe` (Android), `AppleIntelligence` (iPhone) | `phone` |
| Joy's voice (`/v1/audio/speech`) | `Voice.swift` (and Android's `Voice.kt`) → bus `receipts.record` | `JoyCreate`, `kind: speech` | `remote` |

## A receipt

```json
{"v":1,"type":"inference-receipt","issuer":"0x…","payer":"0x…",
 "model":{"id":"claude-opus-5-5"},"prompt":{"hash":"…"},"output":{"hash":"…"},"data":{"hash":"…"},
 "payment":{"chain":"eip155:137","currency":"USDC"},"ts":1766100000000,
 "run":{"provider":"JoyCreate","requested":"joy-ai","ms":1834,"in":812,"out":9,"device":"remote"},
 "sig":{"alg":"eip191","value":"0x…"}}
```

* Named by its CIDv1 (dag-cbor, sha2-256, `bafy…`), byte for byte what
  `@ipld/dag-cbor` gives (the test vector is JoyCreate's).
* `prompt.hash` is SHA-256 of the exact request bytes sent (for the phone's own
  AI, of the exact prompt the phone ran); `output.hash` of the answer (text, then
  each tool call). No words are kept or sent.
* Signed by the phone's own receipt key (`inference-receipt-key.json`, holds no
  funds) over `Joy inference receipt\n<cid without sig>` (EIP-191).

## Cost

* One JSON line per call (under 1 KB) in `inference-receipts/<yyyy-mm>.jsonl`;
  signing takes about a millisecond.
* Free Bitcoin stamp (feature `stamp`, on in the Android and iPhone builds): at
  most once an hour, and only right after a call (no timer, so it never wakes
  the phone), the new receipts' CIDs go into one Merkle tree and only its
  32-byte root goes to the public OpenTimestamps calendars. Pending stamps are
  asked about after 2 hours, for up to 14 days. No chain writes, no pinning.
* `PINEOS_RECEIPTS=off` turns receipts off.

## Bus

`receipts.status`, `receipts.list {limit}`, `receipts.get {cid}` (receipt,
check, its own `.ots` proof as base64 once stamped, Bitcoin block), and
`receipts.record {provider, model, prompt_sha256, output_sha256, ms, kind,
on_phone, in, out}` for calls the native app makes itself. Settings shows a
Receipts panel. Test: `crates/pine-mobile/tests/receipts.mjs`.
