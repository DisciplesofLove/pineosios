//! Remote backends.
//!
//! **Joy / World AI** through JoyCreate's API Gateway on your PC (default
//! port 33110). Turn the gateway on in JoyCreate, open it to the local
//! network, make a key, then set JOY_GATEWAY_URL
//! (e.g. http://192.168.1.20:33110/v1) and JOY_GATEWAY_KEY on the phone.
//! `JOY_MODEL` picks what answers: `joy-ai` (Joy AI's pick for the job, the
//! default), `joycreate` (your main model), or, for keys allowed to use
//! agents, `assistant` / `agent:<id>`.
//!
//! The gateway answers in plain text only: it has no tool calling. So Joy
//! gets the phone's tools described in the system prompt and asks for one by
//! answering with a single JSON line, `{"tool":"sms.send","args":{...}}`,
//! which is parsed here. Sensitive tools still go through the user's
//! confirmation in `Agent`.
//!
//! **Any OpenAI-compatible endpoint** with native tool calling:
//! PINEOS_AI_URL, PINEOS_AI_KEY, PINEOS_AI_MODEL.
//!
//! Feature `remote` is plain http (pure Rust, enough for the gateway on your
//! own network); `remote-tls` adds https.
use crate::{tools::ToolSpec, AiBackend, Msg, Step, ToolCall};
use serde_json::{json, Value};
use std::time::Duration;

pub const JOY_DEFAULT_PORT: u16 = 33110;

/// How every "the PC can't be reached" error starts, so the offline
/// fallback can tell it apart from a wrong key or a model error.
pub(crate) const UNREACHABLE: &str = "Can't reach JoyCreate.";

pub(crate) fn is_unreachable(err: &str) -> bool { err.starts_with(UNREACHABLE) }

/// How a job that was sent but never confirmed starts: the PC may have it,
/// so sending it again could do it twice.
const MAYBE: &str = "Your PC may already have that job.";

pub(crate) fn is_maybe(err: &str) -> bool { err.starts_with(MAYBE) }

/// For a request that must not be done twice: the connection broke after it
/// was sent, or something between the phone and the PC gave up waiting.
fn may_have_arrived(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::Status(code, _) => matches!(code, 504 | 520 | 524),
        ureq::Error::Transport(t) => t.kind() == ureq::ErrorKind::Io,
    }
}

/// How every "the AI account ran out of credit" error starts. The PC
/// answered, but the model behind it (or this key's budget) is used up.
const NO_CREDIT: &str = "Joy's AI is out of credit.";

pub(crate) fn is_out_of_credit(err: &str) -> bool { err.starts_with(NO_CREDIT) }

/// Does a model error mean the account behind it ran out of credit, quota or
/// its usage limit? Covers Anthropic ("credit balance is too low"), OpenAI
/// ("insufficient_quota", "exceeded your current quota"), OpenRouter
/// ("insufficient credits"), Claude sign-in limits ("usage limit") and
/// JoyCreate's own spending cap ("budget").
fn sounds_out_of_credit(msg: &str) -> bool {
    let m = msg.to_lowercase();
    ["credit balance", "out of credit", "insufficient credit", "insufficient_quota", "exceeded your current quota",
     "quota exceeded", "usage limit", "billing", "payment required", "budget"]
        .iter().any(|w| m.contains(w))
}

pub struct RemoteBackend { url: String, key: String, model: String, label: String, text_tools: bool }

impl RemoteBackend {
    /// JoyCreate's gateway first (World AI), then any generic endpoint.
    pub fn from_env() -> Option<Self> {
        Self::joy_from_env().or_else(Self::generic_from_env)
    }

    pub fn joy(url: &str, key: &str, model: &str) -> Self {
        RemoteBackend { url: url.into(), key: key.into(), model: model.into(), label: "joy-ai".into(), text_tools: true }
    }

    pub fn joy_from_env() -> Option<Self> {
        let url = std::env::var("JOY_GATEWAY_URL").ok().filter(|u| !u.is_empty())?;
        let model = std::env::var("JOY_MODEL").ok().filter(|m| !m.is_empty()).unwrap_or_else(|| "joy-ai".into());
        Some(Self::joy(&url, &std::env::var("JOY_GATEWAY_KEY").unwrap_or_default(), &model))
    }

    pub fn generic_from_env() -> Option<Self> {
        Some(RemoteBackend {
            label: "remote".into(),
            url: std::env::var("PINEOS_AI_URL").ok().filter(|u| !u.is_empty())?,
            key: std::env::var("PINEOS_AI_KEY").unwrap_or_default(),
            model: std::env::var("PINEOS_AI_MODEL").unwrap_or_else(|_| "default".into()),
            text_tools: false,
        })
    }

    fn base(&self) -> &str { self.url.trim_end_matches('/') }

    /// What this key may use (`GET /models`). Also the connection test.
    pub fn models(&self) -> Result<Vec<String>, String> {
        let v: Value = agent(8).get(&format!("{}/models", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call().map_err(explain)?
            .into_json().map_err(|e| e.to_string())?;
        Ok(v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect())
    }

    /// `models`, giving up sooner: for looking at several places at once.
    pub(crate) fn models_soon(&self) -> Result<Vec<String>, String> {
        let v: Value = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout(Duration::from_secs(9)).build()
            .get(&format!("{}/models", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call().map_err(explain)?
            .into_json().map_err(|e| e.to_string())?;
        Ok(v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect())
    }

    /// Its address and key.
    pub(crate) fn place(&self) -> (String, String) { (self.base().to_string(), self.key.clone()) }

    /// Apps made in JoyCreate's App Builder that this PC offers (`GET /apps`).
    pub fn apps(&self) -> Result<Value, String> {
        let v: Value = ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).build()
            .get(&format!("{}/apps", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call().map_err(explain)?
            .into_json().map_err(|e| e.to_string())?;
        Ok(v.get("apps").cloned().unwrap_or(v))
    }

    /// Hand a job to ATOM, the autonomous worker in JoyCreate on the PC (`POST /atom/tasks`).
    /// Returns the task's id. ATOM asks the owner before anything goes out.
    pub fn atom_start(&self, request: &str) -> Result<String, String> {
        let v: Value = ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).build()
            .post(&format!("{}/atom/tasks", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .send_json(serde_json::json!({ "request": request }))
            .map_err(|e| if may_have_arrived(&e) { format!("{MAYBE} The connection dropped before it answered, so check JoyCreate before you ask again.") } else { explain(e) })?
            .into_json().map_err(|e| e.to_string())?;
        v["id"].as_str().map(String::from).ok_or_else(|| "JoyCreate didn't say which task it started.".to_string())
    }

    /// How a task handed to ATOM is going: `{status, summary, waiting_on}`.
    pub fn atom_status(&self, id: &str) -> Result<Value, String> {
        let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).build()
            .get(&format!("{}/atom/tasks/{}", self.base(), id))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call();
        match r {
            // JoyCreate forgets its list of jobs when it restarts.
            Err(ureq::Error::Status(404, _)) => Ok(serde_json::json!({ "status": "unknown" })),
            Err(e) => Err(explain(e)),
            Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
        }
    }

    fn post(&self, path: &str, body: Value, secs: u64) -> Result<Value, String> {
        ureq::AgentBuilder::new().timeout(Duration::from_secs(secs)).build()
            .post(&format!("{}{}", self.base(), path))
            .set("Authorization", &format!("Bearer {}", self.key))
            .send_json(body).map_err(explain)?
            .into_json().map_err(|e| e.to_string())
    }

    /// Joy Share: share a file a phone job made (`open` = its `/made/...` path), privately. Answers `{id, name, link}`.
    pub fn share_make(&self, open: &str, kind: &str) -> Result<Value, String> {
        self.post("/share", json!({ "open": open, "kind": kind }), 45)
    }

    /// Joy Share: have the owner's PC get a share from its link. Answers `{id, status}`.
    pub fn share_get(&self, link: &str) -> Result<String, String> {
        let v = self.post("/share/get", json!({ "link": link }), 20)?;
        v["id"].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "JoyCreate didn't say which share it is getting.".to_string())
    }

    /// Joy Share: how a download the PC is doing is going, shaped like an ATOM job (`status`, `summary`, `made`).
    pub fn share_status(&self, id: &str) -> Result<Value, String> {
        let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).build()
            .get(&format!("{}/share/{}", self.base(), id))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call();
        match r {
            Err(ureq::Error::Status(404, _)) => Ok(json!({ "status": "unknown", "summary": "Your PC doesn't know this download any more (JoyCreate restarted). Send the link to Joy again." })),
            Err(e) => Err(explain(e)),
            Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
        }
    }

    /// Ask the owner's PC to get one email ready to send from the owner's own account.
    /// Nothing is sent: the answer says who it would go from and to, with a short-lived `confirm`.
    pub fn mail_prepare(&self, to: &str, subject: &str, body: &str) -> Result<Value, String> {
        self.post("/mail/send", json!({ "to": to, "subject": subject, "body": body }), 8)
    }

    /// Send the email a `mail_prepare` got ready. Only called after the owner approved it on the phone.
    pub fn mail_confirm(&self, confirm: &str) -> Result<Value, String> {
        self.post("/mail/send", json!({ "confirm": confirm }), 75)
    }

    /// Steps ATOM is waiting on the owner for, in jobs this phone started: `[{id, run, request, detail}]`.
    pub fn atom_approvals(&self) -> Result<Value, String> {
        ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).build()
            .get(&format!("{}/atom/approvals", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .call().map_err(explain)?
            .into_json().map_err(|e| e.to_string())
    }

    /// The owner's answer to one of ATOM's questions: allow that step, or not.
    pub fn atom_answer(&self, id: u64, allow: bool) -> Result<Value, String> {
        self.post(&format!("/atom/approvals/{id}"), json!({ "answer": if allow { "allow" } else { "deny" } }), 8)
    }

    /// One plain answer with no tools, for a short piece of writing (a reply for the owner to approve).
    pub fn say(&self, system: &str, user: &str) -> Result<String, String> {
        let resp = self.chat(json!({ "model": self.model, "messages": [
            { "role": "system", "content": system }, { "role": "user", "content": user } ] }))?;
        let text = resp["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() { Err("Joy AI sent an empty answer.".into()) } else { Ok(text) }
    }

    fn chat(&self, body: Value) -> Result<Value, String> {
        // Asked out loud: read the answer as it is written, so Joy can start speaking.
        if crate::stream::listening() && !NO_STREAM.load(std::sync::atomic::Ordering::Relaxed) {
            match self.chat_as_written(&body) {
                Ok(Some(resp)) => return Ok(resp),
                // This gateway doesn't write answers out as they come: ask the usual way from now on.
                Ok(None) => NO_STREAM.store(true, std::sync::atomic::Ordering::Relaxed),
                Err(e) => return Err(e),
            }
        }
        // Sent exactly as fingerprinted for its receipt.
        let sent = body.to_string();
        let started = std::time::Instant::now();
        let resp: Value = agent(180).post(&format!("{}/chat/completions", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Content-Type", "application/json")
            .send_string(&sent).map_err(explain)?
            .into_json().map_err(|e| e.to_string())?;
        pine_receipts::issue(&self.receipt(&body, sent.as_bytes(), &resp, started.elapsed().as_millis() as u64));
        Ok(resp)
    }

    /// The same request with `"stream": true`: sentences go to the voice as
    /// they arrive (see [`crate::stream`]), and the whole answer comes back
    /// in the usual shape. `None`: the gateway refused to answer that way.
    fn chat_as_written(&self, body: &Value) -> Result<Option<Value>, String> {
        use std::io::BufRead;
        let mut body = body.clone();
        body["stream"] = json!(true);
        let sent = body.to_string();
        let started = std::time::Instant::now();
        let resp = match agent(180).post(&format!("{}/chat/completions", self.base()))
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Content-Type", "application/json")
            .set("Accept", "text/event-stream")
            .send_string(&sent) {
            Ok(r) => r,
            // "I don't know that field": not a wrong key, not out of credit.
            Err(ureq::Error::Status(400 | 404 | 405 | 415 | 422 | 501, _)) => return Ok(None),
            Err(e) => return Err(explain(e)),
        };
        let mut words = crate::stream::Words::new();
        let whole = if resp.content_type() == "text/event-stream" {
            let mut model = String::new();
            let mut usage = Value::Null;
            // Tool calls arrive in pieces, by place in the list.
            let mut calls: Vec<(String, String, String)> = Vec::new();
            let mut finished = false;
            for line in std::io::BufReader::new(resp.into_reader()).lines() {
                let line = match line { Ok(l) => l, Err(_) => break };
                let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
                if data == "[DONE]" { finished = true; break }
                let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
                if let Some(e) = v["error"]["message"].as_str() { return Err(e.to_string()) }
                if let Some(m) = v["model"].as_str() { if !m.is_empty() { model = m.to_string() } }
                if v["usage"].is_object() { usage = v["usage"].clone() }
                let choice = &v["choices"][0];
                let delta = &choice["delta"];
                for tc in delta["tool_calls"].as_array().into_iter().flatten() {
                    words.hush();
                    let at = tc["index"].as_u64().unwrap_or(0) as usize;
                    while calls.len() <= at { calls.push(Default::default()) }
                    if let Some(id) = tc["id"].as_str() { calls[at].0 = id.to_string() }
                    if let Some(n) = tc["function"]["name"].as_str() { calls[at].1.push_str(n) }
                    if let Some(a) = tc["function"]["arguments"].as_str() { calls[at].2.push_str(a) }
                }
                if let Some(t) = delta["content"].as_str() { words.push(t) }
                if choice["finish_reason"].is_string() { finished = true }
            }
            // Cut off partway: what was said so far may not be the answer.
            if !finished && words.text().is_empty() && calls.is_empty() {
                return Err(format!("{MAYBE} The answer from JoyCreate stopped partway. Check your connection and ask again."));
            }
            let mut msg = json!({ "role": "assistant", "content": if words.text().is_empty() { Value::Null } else { json!(words.text()) } });
            if !calls.is_empty() {
                msg["tool_calls"] = calls.iter().map(|(id, name, args)| json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args } })).collect();
            }
            json!({ "model": model, "choices": [{ "message": msg }], "usage": usage })
        } else {
            // Answered whole after all: nothing was said early.
            resp.into_json::<Value>().map_err(|e| e.to_string())?
        };
        if whole["choices"][0]["message"]["tool_calls"].as_array().is_none_or(|a| a.is_empty()) { words.finish() }
        pine_receipts::issue(&self.receipt(&body, sent.as_bytes(), &whole, started.elapsed().as_millis() as u64));
        Ok(Some(whole))
    }

    /// The receipt for one answered chat call: what was sent (a fingerprint
    /// of the exact bytes), which model answered, a fingerprint of the
    /// answer (its text, then each tool call, as JoyCreate's are), tokens and time.
    fn receipt(&self, body: &Value, sent: &[u8], resp: &Value, ms: u64) -> pine_receipts::Call {
        let msg = &resp["choices"][0]["message"];
        let mut out = msg["content"].as_str().unwrap_or("").as_bytes().to_vec();
        for t in msg["tool_calls"].as_array().into_iter().flatten() {
            let input: Value = t["function"]["arguments"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or(Value::Null);
            out.extend(json!({ "tool": t["function"]["name"], "input": input }).to_string().into_bytes());
        }
        let requested = body["model"].as_str().unwrap_or(&self.model).to_string();
        let u = &resp["usage"];
        pine_receipts::Call {
            model: resp["model"].as_str().filter(|m| !m.is_empty()).unwrap_or(&requested).to_string(),
            requested,
            provider: if self.label == "joy-ai" { "JoyCreate".into() } else { "OpenAiCompatible".into() },
            on_phone: false,
            kind: None,
            prompt: pine_receipts::sha(sent),
            output: pine_receipts::sha(&out),
            input_tokens: u["prompt_tokens"].as_u64().unwrap_or(0),
            output_tokens: u["completion_tokens"].as_u64().unwrap_or(0),
            ms,
            stopped: false,
            weights: None,
        }
    }
}


/// One client per waiting time, kept: a new one for every request would open
/// a new connection each time, and over the internet that handshake alone
/// costs several hundred milliseconds per step of an answer.
fn agent(read_secs: u64) -> ureq::Agent {
    static KEPT: std::sync::Mutex<Vec<(u64, ureq::Agent)>> = std::sync::Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, a)) = kept.iter().find(|(s, _)| *s == read_secs) { return a.clone() }
    let a = ureq::AgentBuilder::new()
        // The first secure connection over mobile data or a hotspot can take
        // several seconds (radio wake-up, DNS, TLS), so give it room.
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(read_secs))
        .build();
    kept.push((read_secs, a.clone()));
    a
}

/// The gateway in use turned down `"stream": true` once: don't ask again until the app restarts.
static NO_STREAM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Errors in words a phone user can act on. The gateway's own messages
/// (`{"error":{"message":...}}`) are already written that way.
pub(crate) fn explain(e: ureq::Error) -> String {
    match e {
        // The away-from-home link (Cloudflare) answers by itself when the PC
        // or JoyCreate is off: 502 from the tunnel, 530 when it is down.
        // JoyCreate itself answers 502 too, with its reason in JSON, when the
        // model behind it fails; the tunnel's own pages aren't JSON.
        ureq::Error::Status(code, resp) => {
            let body: Value = resp.into_json().unwrap_or(Value::Null);
            let said = body["error"]["message"].as_str().map(str::trim).filter(|m| !m.is_empty());
            let budget = body["error"]["type"] == "budget_reached";
            match said {
                Some(m) if budget || sounds_out_of_credit(m) => {
                    let m: String = m.chars().take(160).collect();
                    format!("{NO_CREDIT} The AI account JoyCreate uses needs topping up, or add a backup model in JoyCreate Settings. ({m})")
                }
                _ if matches!(code, 502 | 503 | 504 | 520..=530) => format!("{UNREACHABLE} Is your PC on, with JoyCreate open? (error {code})"),
                Some(m) => m.to_string(),
                None => format!("The AI service answered with error {code}."),
            }
        }
        ureq::Error::Transport(t) => {
            let s = t.to_string();
            // Only a build without TLS rejects the https scheme itself. Other
            // errors carry the https:// address too, so don't look at the text.
            if t.kind() == ureq::ErrorKind::UnknownScheme {
                "This build of PineOS can't open secure (https) links yet. Use your PC's address on Wi-Fi or Tailscale instead.".into()
            } else {
                format!("{UNREACHABLE} Is your PC on, with API Gateway turned on? Away from home, the phone needs your away-from-home link. ({s})")
            }
        }
    }
}

/// Make what the user typed into a gateway base URL.
///
/// * On your own network or Tailscale: "192.168.1.20", "100.101.102.103",
///   "my-pc" or "my-pc.tailnet.ts.net" become `http://…:33110/v1`.
/// * A tunnel link ("https://my-pc.tailnet.ts.net",
///   "https://words.trycloudflare.com", or a public name typed without
///   `https://`) stays https on its own port.
pub fn normalize_joy_url(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() { return String::new() }
    let (scheme, rest) = match s.split_once("://") { Some((a, b)) => (Some(a), b), None => (None, s) };
    let (host, path) = match rest.split_once('/') { Some((h, p)) => (h, format!("/{p}")), None => (rest, String::new()) };
    let private = host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.')
        || [".local", ".lan", ".home", ".internal", ".ts.net"].iter().any(|t| host.ends_with(t));
    let scheme = scheme.unwrap_or(if host.contains(':') || private { "http" } else { "https" });
    let host = if host.contains(':') || scheme == "https" { host.to_string() } else { format!("{host}:{JOY_DEFAULT_PORT}") };
    let path = if path.is_empty() { "/v1".to_string() } else { path };
    format!("{scheme}://{host}{path}")
}

/// Is a JoyCreate gateway answering at this base URL? No key needed: the
/// gateway serves its price list to anyone.
pub fn is_joy_gateway(base: &str, timeout: Duration) -> bool {
    let a = ureq::AgentBuilder::new().timeout_connect(timeout).timeout_read(timeout * 4).build();
    match a.get(&format!("{}/x402", base.trim_end_matches('/'))).call() {
        Ok(r) => r.status() == 200,
        Err(_) => false,
    }
}

/// Look for JoyCreate gateways on the phone's own network (the /24 around
/// its address, default port). Takes about two seconds.
pub fn discover_joy() -> Vec<String> {
    // The local address the OS would use to reach the internet; no packet is sent.
    let Some(std::net::IpAddr::V4(me)) = std::net::UdpSocket::bind("0.0.0.0:0").ok()
        .and_then(|s| { s.connect("192.0.2.1:9").ok()?; s.local_addr().ok() }).map(|a| a.ip()) else { return vec![] };
    if !me.is_private() { return vec![] }
    let [a, b, c, _] = me.octets();
    let handles: Vec<_> = (1..255u8).map(|d| std::thread::spawn(move || {
        let ip = std::net::Ipv4Addr::new(a, b, c, d);
        let addr = std::net::SocketAddr::from((ip, JOY_DEFAULT_PORT));
        std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(700)).ok()?;
        let base = format!("http://{ip}:{JOY_DEFAULT_PORT}/v1");
        is_joy_gateway(&base, Duration::from_millis(1500)).then_some(base)
    })).collect();
    handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
}

/// Tool names use dots; most APIs only allow [a-zA-Z0-9_-].
fn wire(name: &str) -> String { name.replace('.', "__") }
fn unwire(name: &str) -> String { name.replace("__", ".") }

const PERSONA: &str = "You are Joy, the assistant built into this phone (PineOS). Be brief and friendly.";

/// When Joy shows her plan first (tool `plan.show`).
const PLAN_RULE: &str = "Before a job of three or more steps, or any job inside another app (screen.* tools), show your plan with plan.show and wait for the owner's go. Short jobs just get done.";

/// The owner's request, with what Joy remembers about it in front, marked so
/// the model doesn't take it for something the owner just said.
fn with_known(known: Option<&str>, text: &str) -> String {
    match known {
        Some(k) => format!("[What you remember that may help, from the owner's phone. Use it quietly; don't repeat it back unless asked.]\n{k}\n\n[The owner says]\n{text}"),
        None => text.to_string(),
    }
}

fn text_tool_prompt(tools: &[ToolSpec]) -> String {
    let mut p = format!(
        "{PERSONA}\n\nYou can act on the phone with tools. To use one, reply with ONLY a single JSON object on one line and nothing else, like:\n\
         {{\"tool\":\"sms.send\",\"args\":{{\"to\":\"+15551234\",\"body\":\"On my way\"}}}}\n\
         You then get the tool's result and can use another tool or answer the user. The phone asks the user to confirm calls and texts, so don't ask for permission yourself. \
         When no tool is needed, just answer in plain words: short, no Markdown, no asterisks or headings (the phone shows your text as is). Never invent a tool result. {PLAN_RULE}\n\nTools:\n");
    for t in tools {
        let args: Vec<String> = t.parameters["properties"].as_object().into_iter().flatten().map(|(k, _)| {
            let required = t.parameters["required"].as_array().is_some_and(|r| r.iter().any(|x| x == k));
            if required { k.clone() } else { format!("{k} (optional)") }
        }).collect();
        p.push_str(&format!("- {}: {}. args: {}\n", t.name, t.description, if args.is_empty() { "none".into() } else { args.join(", ") }));
    }
    p
}

/// Find a `{"tool": ...}` request in the model's answer. Models wrap it in
/// code fences or add a sentence around it often enough to be forgiving.
fn parse_text_tool(text: &str, tools: &[ToolSpec]) -> Option<ToolCall> {
    let bytes = text.as_bytes();
    for (start, _) in text.match_indices('{') {
        let (mut depth, mut in_str, mut esc) = (0i32, false, false);
        for (i, &b) in bytes[start..].iter().enumerate() {
            if in_str {
                if esc { esc = false } else if b == b'\\' { esc = true } else if b == b'"' { in_str = false }
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(v) = serde_json::from_str::<Value>(&text[start..=start + i]) {
                            if let Some(name) = v["tool"].as_str().map(unwire) {
                                if tools.iter().any(|t| t.name == name) {
                                    let args = if v["args"].is_object() { v["args"].clone() } else { json!({}) };
                                    return Some(ToolCall { name, args });
                                }
                            }
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    None
}

impl RemoteBackend {
    fn next_step_text(&mut self, history: &[Msg], tools: &[ToolSpec]) -> Result<Step, String> {
        let mut messages = vec![json!({ "role": "system", "content": text_tool_prompt(tools) })];
        let mut known = None;
        for m in history {
            match m {
                Msg::Known { text } => known = Some(text.as_str()),
                Msg::User { text } => messages.push(json!({ "role": "user", "content": with_known(known.take(), text) })),
                Msg::Assistant { text } => messages.push(json!({ "role": "assistant", "content": text })),
                Msg::Tool { call, result } => {
                    messages.push(json!({ "role": "assistant", "content": json!({ "tool": call.name, "args": call.args }).to_string() }));
                    messages.push(json!({ "role": "user", "content":
                        format!("[Result of {}] {result}\nTell the user what happened in plain words, or use another tool if more is needed.", call.name) }));
                }
            }
        }
        let resp = self.chat(json!({ "model": self.model, "messages": messages }))?;
        let text = resp["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
        match parse_text_tool(&text, tools) {
            Some(call) => Ok(Step::Call(call)),
            None if text.is_empty() => Err("Joy AI sent an empty answer.".into()),
            None => Ok(Step::Reply(text)),
        }
    }
}

impl AiBackend for RemoteBackend {
    fn name(&self) -> &str { &self.label }

    fn next_step(&mut self, history: &[Msg], tools: &[ToolSpec]) -> Result<Step, String> {
        if self.text_tools { return self.next_step_text(history, tools) }
        let mut messages = vec![json!({ "role": "system", "content": format!("{PERSONA} Use the tools to act on the phone. {PLAN_RULE}") })];
        let mut known = None;
        for (i, m) in history.iter().enumerate() {
            match m {
                Msg::Known { text } => known = Some(text.as_str()),
                Msg::User { text } => messages.push(json!({ "role": "user", "content": with_known(known.take(), text) })),
                Msg::Assistant { text } => messages.push(json!({ "role": "assistant", "content": text })),
                Msg::Tool { call, result } => {
                    let id = format!("call_{i}");
                    messages.push(json!({ "role": "assistant", "content": null, "tool_calls": [{
                        "id": id, "type": "function",
                        "function": { "name": wire(&call.name), "arguments": call.args.to_string() } }] }));
                    messages.push(json!({ "role": "tool", "tool_call_id": id, "content": result.to_string() }));
                }
            }
        }
        let tools: Vec<Value> = tools.iter().map(|t| json!({ "type": "function", "function": {
            "name": wire(t.name), "description": t.description, "parameters": t.parameters } })).collect();
        let resp = self.chat(json!({ "model": self.model, "messages": messages, "tools": tools }))?;
        let msg = &resp["choices"][0]["message"];
        if let Some(tc) = msg["tool_calls"].as_array().and_then(|a| a.first()) {
            let args = tc["function"]["arguments"].as_str()
                .and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Value::Null);
            return Ok(Step::Call(ToolCall { name: unwire(tc["function"]["name"].as_str().unwrap_or("")), args }));
        }
        Ok(Step::Reply(msg["content"].as_str().unwrap_or("").to_string()))
    }
}

/// Tests: read one whole HTTP request, so answering doesn't reset a connection the client is still writing to.
#[cfg(test)]
pub(crate) fn read_request(s: &std::net::TcpStream) {
    use std::io::{BufRead, BufReader, Read};
    let mut r = BufReader::new(s);
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap_or(0) == 0 { return }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap_or(0) }
        if h.trim().is_empty() { break }
    }
    let _ = r.read_exact(&mut vec![0; len]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tools, Agent, Outcome, ToolHost};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::{Arc, Mutex};

    #[test]
    fn urls() {
        assert_eq!(normalize_joy_url("192.168.1.20"), "http://192.168.1.20:33110/v1");
        assert_eq!(normalize_joy_url(" 192.168.1.20:4000/ "), "http://192.168.1.20:4000/v1");
        assert_eq!(normalize_joy_url("http://pc.local:33110/v1/"), "http://pc.local:33110/v1");
        assert_eq!(normalize_joy_url(""), "");
        // Tailscale on the phone: private address or name, plain http.
        assert_eq!(normalize_joy_url("100.101.102.103"), "http://100.101.102.103:33110/v1");
        assert_eq!(normalize_joy_url("my-pc.tail1234.ts.net"), "http://my-pc.tail1234.ts.net:33110/v1");
        // Tunnel links are https on their own port.
        assert_eq!(normalize_joy_url("https://my-pc.tail1234.ts.net/"), "https://my-pc.tail1234.ts.net/v1");
        assert_eq!(normalize_joy_url("gentle-words-here.trycloudflare.com"), "https://gentle-words-here.trycloudflare.com/v1");
        assert_eq!(normalize_joy_url("https://joy.example.com/v1"), "https://joy.example.com/v1");
    }

    #[test]
    fn credit_errors_are_told_apart() {
        assert!(sounds_out_of_credit("Anthropic API error 400: Your credit balance is too low to access the Anthropic API."));
        assert!(sounds_out_of_credit("OpenAI: You exceeded your current quota, please check your plan and billing details. (insufficient_quota)"));
        assert!(sounds_out_of_credit("Claude AI usage limit reached|1765000000"));
        assert!(!sounds_out_of_credit("Ollama: connection refused"));
        assert!(!sounds_out_of_credit("That key was switched off in JoyCreate."));
    }

    fn answer_once(status: &str, body: &'static str) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let status = status.to_string();
        std::thread::spawn(move || if let Some(Ok(mut s)) = l.incoming().next() {
            read_request(&s);
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        });
        RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai").say("s", "hi").unwrap_err()
    }

    #[test]
    fn out_of_credit_is_not_unreachable() {
        let e = answer_once("502 Bad Gateway", r#"{"error":{"message":"Your credit balance is too low to access the Anthropic API.","type":"server_error"}}"#);
        assert!(is_out_of_credit(&e) && !is_unreachable(&e), "{e}");
        let e = answer_once("429 Too Many Requests", r#"{"error":{"message":"This month's spending limit is reached.","type":"budget_reached"}}"#);
        assert!(is_out_of_credit(&e), "{e}");
        // The tunnel's own page when the PC is off: still "can't reach".
        let e = answer_once("502 Bad Gateway", "<html>Bad gateway</html>");
        assert!(is_unreachable(&e), "{e}");
        // Another model error from JoyCreate keeps the old behaviour.
        let e = answer_once("502 Bad Gateway", r#"{"error":{"message":"Ollama: connection refused","type":"server_error"}}"#);
        assert!(is_unreachable(&e), "{e}");
    }

    #[test]
    fn finds_tool_requests_in_text() {
        let t = tools::catalog();
        let c = parse_text_tool("Sure!\n```json\n{\"tool\":\"sms.send\",\"args\":{\"to\":\"+1555\",\"body\":\"a {brace} \\\"q\\\"\"}}\n```", &t).unwrap();
        assert_eq!(c.name, "sms.send");
        assert_eq!(c.args["body"], "a {brace} \"q\"");
        assert_eq!(parse_text_tool("{\"tool\":\"power__battery\"}", &t).unwrap().name, "power.battery");
        assert!(parse_text_tool("Your battery is at {76}%.", &t).is_none());
        assert!(parse_text_tool("{\"tool\":\"rm.rf\",\"args\":{}}", &t).is_none(), "unknown tools are just text");
    }

    /// A stand-in for JoyCreate's gateway: plain-text answers only, key
    /// checked, and it records what the phone sent.
    fn fake_gateway(answers: Vec<&'static str>) -> (String, Arc<Mutex<Vec<Value>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for mut s in listener.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut first, mut len, mut auth) = (String::new(), 0usize, false);
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    let l = h.to_ascii_lowercase();
                    if let Some(v) = l.strip_prefix("content-length:") { len = v.trim().parse().unwrap() }
                    if l.trim() == "authorization: bearer jc_test" { auth = true }
                    if h.trim().is_empty() { break }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let (status, out) = if first.starts_with("GET /v1/x402") {
                    ("200 OK", json!({ "x402": [] }))
                } else if !auth {
                    ("401 Unauthorized", json!({ "error": { "message": "A valid API key is needed. Make one on the API Gateway page in JoyCreate." } }))
                } else if first.starts_with("GET /v1/models") {
                    ("200 OK", json!({ "data": [{ "id": "joycreate" }, { "id": "joy-ai" }] }))
                } else {
                    log.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                    ("200 OK", json!({ "choices": [{ "message": { "role": "assistant", "content": answers.next().unwrap_or("done") } }] }))
                };
                let out = out.to_string();
                write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
            }
        });
        (url, seen)
    }

    #[test]
    fn every_answer_from_the_pc_leaves_a_signed_receipt() {
        let dir = std::env::temp_dir().join(format!("pine-agent-receipts-{}", std::process::id()));
        pine_receipts::install(&dir).unwrap();
        let dir = pine_receipts::data_dir().unwrap();
        let (url, seen) = fake_gateway(vec!["Here's a short reply."]);
        let b = RemoteBackend::joy(&url, "jc_test", "joy-ai");
        assert_eq!(b.say("Write a reply.", "Thanks Sam").unwrap(), "Here's a short reply.");
        let sent = seen.lock().unwrap()[0].to_string();
        let prompt = hex_of(&pine_receipts::sha(sent.as_bytes()));
        let k = pine_receipts::recent(&dir, 50).into_iter().find(|k| k.receipt["prompt"]["hash"] == prompt.as_str())
            .expect("a receipt for the exact request the PC got");
        assert_eq!(k.receipt["output"]["hash"], hex_of(&pine_receipts::sha(b"Here's a short reply.")).as_str());
        assert_eq!(k.receipt["model"]["id"], "joy-ai");
        assert_eq!(k.receipt["run"]["provider"], "JoyCreate");
        assert_eq!(k.receipt["run"]["device"], "remote");
        let c = pine_receipts::check(&k.cid, &k.receipt).unwrap();
        assert!(c.cid_matches && c.issuer_signed, "{c:?}");
        // A failed call leaves none. (Other tests write receipts at the same
        // time, so this looks for the failed call's own model name, not a count.)
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai-unreachable").say("s", "u").is_err());
        assert!(!pine_receipts::recent(&dir, 200).iter().any(|k| k.receipt["model"]["id"] == "joy-ai-unreachable"));
    }

    fn hex_of(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

    struct Phone(Vec<String>);
    impl ToolHost for Phone {
        fn execute(&mut self, c: &ToolCall) -> Result<Value, String> {
            self.0.push(format!("{} {}", c.name, c.args));
            Ok(match c.name.as_str() { "power.battery" => json!({ "percent": 81, "charging": false }), _ => json!({ "sent": true }) })
        }
    }

    #[test]
    fn joy_acts_on_the_phone_through_a_text_only_gateway() {
        let (url, seen) = fake_gateway(vec![
            r#"{"tool":"power.battery","args":{}}"#,
            "You're at 81%, not charging.",
            "```json\n{\"tool\":\"sms.send\",\"args\":{\"to\":\"+15551234\",\"body\":\"On my way\"}}\n```",
            "Sent!",
        ]);
        assert!(is_joy_gateway(&url, Duration::from_secs(2)));
        assert!(RemoteBackend::joy(&url, "wrong", "joy-ai").models().unwrap_err().contains("API Gateway page"));
        let b = RemoteBackend::joy(&url, "jc_test", "joy-ai");
        assert_eq!(b.models().unwrap(), ["joycreate", "joy-ai"]);

        let mut agent = Agent::new(Box::new(b));
        let mut phone = Phone(vec![]);
        match agent.ask("how's my battery?", &mut phone).unwrap() {
            Outcome::Reply { text, actions } => { assert!(text.contains("81%")); assert_eq!(actions[0].name, "power.battery") }
            o => panic!("{o:?}"),
        }
        // Texts still need the user's yes, whatever the remote model says.
        assert!(matches!(agent.ask("tell +15551234 I'm on my way", &mut phone).unwrap(), Outcome::NeedsConfirmation { .. }));
        assert_eq!(phone.0.len(), 1);
        assert!(matches!(agent.confirm(true, &mut phone).unwrap(), Outcome::Reply { .. }));
        assert_eq!(phone.0[1], r#"sms.send {"body":"On my way","to":"+15551234"}"#);

        let seen = seen.lock().unwrap();
        assert!(seen[0].get("tools").is_none(), "no native tool calling for the gateway");
        assert!(seen[0]["messages"][0]["content"].as_str().unwrap().contains("- sms.send: Send a text message. args: body, to"));
        assert!(seen[1]["messages"].as_array().unwrap().iter().any(|m| m["content"].as_str().is_some_and(|c| c.starts_with("[Result of power.battery]"))));
    }
    /// A gateway that writes its answer out a piece at a time, or refuses to (`refuse`).
    fn writing_gateway(pieces: Vec<&'static str>, refuse: bool) -> (String, Arc<Mutex<Vec<Value>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap() }
                    if h.trim().is_empty() { break }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let asked: Value = serde_json::from_slice(&body).unwrap();
                let streamed = asked["stream"] == true;
                log.lock().unwrap().push(asked);
                if streamed && refuse {
                    let out = json!({ "error": { "message": "unknown field stream" } }).to_string();
                    write!(s, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
                } else if streamed {
                    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
                    for p in &pieces {
                        write!(s, "data: {}\n\n", json!({ "model": "joy-ai", "choices": [{ "delta": { "content": p } }] })).unwrap();
                        s.flush().unwrap();
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    write!(s, "data: {}\n\ndata: [DONE]\n\n", json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] })).unwrap();
                } else {
                    let out = json!({ "choices": [{ "message": { "role": "assistant", "content": pieces.concat() } }] }).to_string();
                    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
                }
            }
        });
        (url, seen)
    }

    fn listen_in() -> Arc<Mutex<Vec<(String, std::time::Instant)>>> {
        let said = Arc::new(Mutex::new(Vec::new()));
        let s = said.clone();
        crate::stream::set_speaker(move |t| s.lock().unwrap().push((t.to_string(), std::time::Instant::now())));
        said
    }

    #[test]
    fn a_spoken_question_is_answered_a_sentence_at_a_time() {
        let _l = crate::stream::test_lock();
        NO_STREAM.store(false, std::sync::atomic::Ordering::Relaxed);
        let said = listen_in();
        let (url, seen) = writing_gateway(vec!["It's sunny ", "in Mesa today. ", "Take a hat, ", "it will be hot ", "this afternoon."], false);
        let mut b = RemoteBackend::joy(&url, "jc_test", "joy-ai");
        crate::stream::begin(true);
        let step = b.next_step(&[Msg::User { text: "what's the weather".into() }], &[]).unwrap();
        let done = std::time::Instant::now();
        assert_eq!(step, Step::Reply("It's sunny in Mesa today. Take a hat, it will be hot this afternoon.".into()));
        let said = said.lock().unwrap();
        assert_eq!(said.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["It's sunny in Mesa today.", "Take a hat, it will be hot this afternoon."]);
        assert!(done.duration_since(said[0].1) >= Duration::from_millis(80), "the first sentence was said while the rest was still coming");
        assert_eq!(seen.lock().unwrap()[0]["stream"], true);
        let (_, whole) = crate::stream::end("It's sunny in Mesa today. Take a hat, it will be hot this afternoon.");
        assert!(whole, "nothing is left to say");
        // Typed: asked the usual way, nothing said.
        crate::stream::begin(false);
        b.next_step(&[Msg::User { text: "what's the weather".into() }], &[]).unwrap();
        assert!(seen.lock().unwrap()[1].get("stream").is_none());
        assert_eq!(said.len(), 2);
        crate::stream::end("");
    }

    #[test]
    fn a_gateway_that_cannot_write_as_it_goes_still_answers() {
        let _l = crate::stream::test_lock();
        NO_STREAM.store(false, std::sync::atomic::Ordering::Relaxed);
        let said = listen_in();
        let (url, seen) = writing_gateway(vec!["Your timer is set."], true);
        let mut b = RemoteBackend::joy(&url, "jc_test", "joy-ai");
        crate::stream::begin(true);
        assert_eq!(b.next_step(&[Msg::User { text: "hi".into() }], &[]).unwrap(), Step::Reply("Your timer is set.".into()));
        assert!(said.lock().unwrap().is_empty(), "the page says the answer, as before");
        assert!(!crate::stream::end("Your timer is set.").1);
        // It was asked once with "stream", then the usual way, and is not asked with it again.
        crate::stream::begin(true);
        b.next_step(&[Msg::User { text: "hi".into() }], &[]).unwrap();
        crate::stream::end("");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.iter().map(|v| v["stream"] == true).collect::<Vec<_>>(), [true, false, false]);
        NO_STREAM.store(false, std::sync::atomic::Ordering::Relaxed);
    }

}
