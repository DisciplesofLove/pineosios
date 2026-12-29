//! The PineOS shell in the app's web view.
//!
//! The screen is the shared pine-shell component tree rendered to HTML on
//! the Rust side. `bridge.js` (in the page) turns taps into [`UiAction`]s,
//! sends them to the app, and swaps in the HTML that comes back. Android and
//! iOS use the same page; only the transport differs (a JavaScript
//! interface on Android, a WKScriptMessageHandler on iOS).
use crate::{joy, Runtime};
use pine_core::bus::Response;
use pine_shell::{app_label, render_html, Line, Network, Note, Page, PlanView, ShellState, View, APPS_JS};
use serde::Deserialize;
use serde_json::{json, Value};

pub const BRIDGE_JS: &str = include_str!("bridge.js");
pub const QUICK_JS: &str = include_str!("quick.js");
pub const SPACE_JS: &str = include_str!("space.js");
pub const AVATARS_JS: &str = include_str!("avatars.js");
pub const PLAY_JS: &str = include_str!("play.js");
pub const ALONG_JS: &str = include_str!("along.js");
const SPACE_CSS: &str = include_str!("space.css");
/// pdf.js (Mozilla, Apache-2.0; assets/pdfjs/LICENSE), handed to the page
/// the first time a PDF opens, so the page itself stays small.
const PDFJS: &str = include_str!("../assets/pdfjs/pdf.min.mjs");
const PDFJS_WORKER: &str = include_str!("../assets/pdfjs/pdf.worker.min.mjs");

/// Looks for a site's logo off the UI thread, one look per site at a time.
fn site_icon_later(dir: std::path::PathBuf, url: String) {
    use std::sync::{Mutex, OnceLock};
    static BUSY: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let host = pine_apps::siteicon::host_of(&url);
    if host.is_empty() { return }
    let busy = BUSY.get_or_init(Default::default);
    if !busy.lock().map(|mut b| b.insert(host.clone())).unwrap_or(false) { return }
    std::thread::spawn(move || {
        pine_apps::siteicon::fetch(&dir, &url);
        if let Ok(mut b) = busy.lock() { b.remove(&host); }
    });
}

/// Answers the page's `pine.blob` asks, as `\u{1}` then JSON: `{"text"}`, `{"b64"}` or `{"error"}`.
pub fn blob(rt: &Runtime, a: &Value) -> String {
    let r = match a["what"].as_str().unwrap_or("") {
        "pdfjs" => json!({ "text": PDFJS }),
        "pdfworker" => json!({ "text": PDFJS_WORKER }),
        "pdf" => match ok(rt.call("pdf", "bytes", json!({ "path": a["path"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        "photo" => match ok(rt.call("photo", "bytes", json!({ "path": a["path"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        // A Memory Garden photo, by its id.
        "garden" => match a["id"].as_str().filter(|id| crate::home::garden_id_ok(id)).and_then(|id| std::fs::read(crate::home::garden_dir().join(format!("{id}.jpg"))).ok()) {
            Some(b) => json!({ "b64": pine_apps::b64::encode(&b) }),
            None => json!({ "error": "That photo isn't in the garden any more." }),
        },
        // Website apps' own logos, by address: kept on the phone ("wait" while it looks the first time, "none").
        "siteicons" => {
            let dir = pine_core::runtime_dir().join("siteicons");
            let mut out = serde_json::Map::new();
            for url in a["urls"].as_array().into_iter().flatten().filter_map(|u| u.as_str()).take(40) {
                let v = match pine_apps::siteicon::cached(&dir, url) {
                    pine_apps::siteicon::Cached::Have(d) => d,
                    pine_apps::siteicon::Cached::None => "none".into(),
                    pine_apps::siteicon::Cached::Unknown => { site_icon_later(dir.clone(), url.to_string()); "wait".into() }
                };
                out.insert(url.to_string(), Value::String(v));
            }
            json!({ "icons": out })
        }
        // Photo's save: the page needs the new file's name (for the phone's gallery), so it comes back as data.
        "photosave" => match ok(rt.call("photo", "save", json!({ "path": a["path"], "b64": a["b64"], "replace": a["replace"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        "svg" => match ok(rt.call("vector", "text", json!({ "path": a["path"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        "vectorsave" => match ok(rt.call("vector", "save", json!({ "path": a["path"], "text": a["text"], "replace": a["replace"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        // A picture in a text, from the phone's own store. `max`: pixels on its long side.
        "textpic" => match ok(rt.call("messages", "picture", json!({ "id": a["id"], "max": a["max"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        // The picture waiting to go out in a text, to show beside the Send button.
        "textout" => match ok(rt.call("messages", "attached", json!({}))).ok().and_then(|v| v["path"].as_str().map(String::from)).filter(|p| pine_chat::picked_picture(p)).and_then(|p| std::fs::read(p).ok()) {
            Some(b) => json!({ "mime": "image/jpeg", "b64": pine_apps::b64::encode(&b) }),
            None => json!({ "error": "That picture isn't ready any more." }),
        },
        "layoutimg" => match ok(rt.call("layout", "image", json!({ "asset": a["asset"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        "slideimg" => match ok(rt.call("slides", "image", json!({ "part": a["part"] }))) { Ok(v) => v, Err(e) => json!({ "error": e }) },
        // An app the owner made: what it kept, and keeping it (no new screen, so the app isn't redrawn).
        "madedata" => match a["id"].as_str().and_then(crate::made::get) { Some(m) => json!({ "text": m.data }), None => json!({ "error": "That app isn't on this phone any more." }) },
        "madesave" => match (a["id"].as_str().and_then(crate::made::get), a["data"].as_str()) {
            (Some(mut m), Some(d)) if d.len() <= crate::made::MOST_DATA && serde_json::from_str::<Value>(d).is_ok() => { m.data = d.to_string(); match crate::made::save(&m) { Ok(()) => json!({ "text": "saved" }), Err(e) => json!({ "error": e }) } }
            (Some(_), Some(_)) => json!({ "error": "That is more than an app can keep." }),
            _ => json!({ "error": "That app isn't on this phone any more." }),
        },
        w => json!({ "error": format!("unknown blob {w}") }),
    };
    // Marked so the page can't take a screen for data, or data for a screen.
    format!("\u{1}{r}")
}

/// Styles for the parts only the phone apps add (the Joy settings form, the voice controls).
const PM_CSS: &str = "\
.pm-all{align-self:center;display:flex;flex-direction:column;align-items:center;gap:4px;margin:0 0 6px;padding:4px 18px;border:0;background:none;color:var(--j-ink-2);font:600 11px var(--j-font);letter-spacing:.04em}\
.pm-all i{display:block;width:34px;height:4px;border-radius:4px;background:var(--j-ink-2);opacity:.55}\
.pm-atomnote{position:fixed;bottom:104px;left:12px;right:12px;z-index:60;background:rgba(18,18,48,.97);box-shadow:0 10px 30px rgba(0,0,0,.5);display:flex;flex-direction:column;gap:2px;text-align:left;padding:11px 14px;font:inherit;color:var(--j-ink);border:1px solid rgb(var(--j-a2) / .55);border-radius:16px;animation:pm-up .18s ease-out}\
.pm-atomnote span{font-size:13px;color:var(--j-ink-3)}\
.pm-atomnote.failed{border-color:rgba(255,107,139,.5)}\
.pm-drawer{position:fixed;inset:0;z-index:40;display:flex;flex-direction:column;background:rgba(6,7,26,.96);backdrop-filter:blur(18px);animation:pm-up .18s ease-out}\
@keyframes pm-up{from{transform:translateY(28px);opacity:0}to{transform:none;opacity:1}}\
.pm-dhead{display:flex;gap:10px;align-items:center;padding:14px 14px 10px}\
.pm-dclose{flex:none;width:40px;height:40px;border-radius:50%;border:1px solid var(--j-glass-edge);background:rgba(255,255,255,.07);color:var(--j-ink);font-size:24px;line-height:1}\
#pm-appsearch{flex:1;min-width:0;height:40px;padding:0 14px;border-radius:20px;border:1px solid var(--j-glass-edge);background:rgba(255,255,255,.07);color:var(--j-ink);font:500 15px var(--j-font);outline:none}\
.pm-dgrid{flex:1;overflow-y:auto;display:grid;grid-template-columns:repeat(4,1fr);gap:16px 6px;padding:8px 10px 24px;align-content:start}\
.pm-aapp,.pm-sapp{display:flex;flex-direction:column;align-items:center;gap:6px;padding:0;border:0;background:none;color:var(--j-ink);font:500 11px var(--j-font);min-width:0}\
.pm-aapp i,.pm-sapp i{display:grid;place-items:center;width:52px;height:52px;border-radius:15px;background:rgba(255,255,255,.1) center/cover no-repeat;font:700 20px var(--j-font);font-style:normal;color:var(--j-ink)}\
.pm-sicon{background:linear-gradient(140deg,#4f6bff,#8a4dff)!important}.pm-wicon{background:linear-gradient(140deg,hsl(var(--h) 75% 55%),hsl(calc(var(--h) + 30) 70% 42%))!important;color:#fff!important}.pm-sicon svg{width:26px;height:26px;color:#fff}\
.pm-aapp i.has{background-color:transparent;color:transparent}\
.pm-aapp span,.pm-sapp span{max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
.pm-aapp[hidden],.pm-sapp[hidden]{display:none}\
.pm-menu{position:fixed;inset:0;z-index:50;display:flex;align-items:flex-end}\
.pm-mscrim{position:absolute;inset:0;border:0;background:rgba(0,0,0,.5)}\
.pm-msheet{position:relative;flex:1;min-width:0;box-sizing:border-box;max-height:82vh;overflow-y:auto;display:flex;flex-direction:column;gap:10px;margin:12px;padding:18px;border-radius:22px;animation:pm-up .16s ease-out}\
.pm-msheet b{font:600 17px var(--j-display);color:var(--j-ink);text-align:center;margin-bottom:4px}\
.pm-msheet button{padding:14px;border-radius:14px;font:600 15px var(--j-font);background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-msheet button.primary{background:var(--j-grad-aurora);color:#fff;border-color:transparent}\
.pm-msheet input{padding:13px 12px;border-radius:14px;border:1px solid rgba(255,255,255,.14);background:rgba(0,0,0,.28);color:var(--j-ink);font:400 15px var(--j-font);min-width:0;flex:1}\
.pm-mrow{display:flex;gap:8px;min-width:0}\
.pm-mrow input{width:0}\
.pm-mrow button{flex:none}\
.p-apps.pm-paged{display:flex;flex-direction:column;flex:0 1 auto;min-height:0;padding:0;overflow:hidden;max-height:none}\
.pm-pager{flex:0 1 auto;min-height:0;display:flex;overflow:hidden;touch-action:pan-y}\
.pm-track{display:flex;flex:1 1 auto;min-width:0;min-height:0;will-change:transform}\
.pm-track.go{transition:transform .24s cubic-bezier(.2,.8,.2,1)}\
.pm-page{flex:0 0 100%;min-width:0;box-sizing:border-box;touch-action:pan-y;display:grid;grid-template-columns:repeat(4,1fr);gap:12px 8px;padding:0 18px 12px;align-content:start;min-height:0;overflow-y:auto;scrollbar-width:none}\
.pm-page::-webkit-scrollbar{display:none}\
.pm-page.pm-today{display:block;align-content:normal;padding:0 16px 12px;color:var(--j-ink)}\
.pm-on-today .p-clock,.pm-on-today .p-notes{display:none}\
.pm-on-today .p-ask-row{margin-top:14px}\
.pm-on-today .pm-page.pm-today{max-height:none;height:calc(100vh - 262px)}\
.pm-today h2{margin:8px 4px 2px;font:600 30px/1.1 var(--j-display);letter-spacing:-.02em}\
.pm-today h4{margin:16px 4px 8px;font:600 12px var(--j-font);letter-spacing:.08em;text-transform:uppercase;color:var(--j-ink-3)}\
.pm-tsum{margin:0 4px 12px;color:var(--j-ink-2);font:400 15px var(--j-font)}\
.pm-tcard{display:flex;flex-direction:column;gap:4px;padding:12px 14px;border-radius:16px;margin-bottom:8px}\
.pm-tcard small{color:var(--j-ink-3);font:500 11px var(--j-font)}\
.pm-tcard b{font:600 15px var(--j-font)}\
.pm-tcard span{color:var(--j-ink-2);font:400 14px/1.4 var(--j-font);display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden}\
.pm-atom.waiting small{color:#ffd38a}\
.pm-atom.done small{color:#8ff3e0}\
.pm-atom.failed small{color:#ffb3c8}\
.pm-dlabel{display:flex;flex-direction:column;gap:6px;width:100%;color:var(--j-ink-3);font:500 12px var(--j-font)}\
.pm-dtext{width:100%;box-sizing:border-box;padding:10px 12px;border-radius:12px;border:1px solid var(--j-glass-edge);background:rgba(255,255,255,.07);color:var(--j-ink);font:400 15px/1.4 var(--j-font);outline:none;resize:none;-webkit-user-select:text;user-select:text}\
.pm-dnote{width:100%;margin:0;color:var(--j-ink-2);font:400 14px/1.4 var(--j-font)}\
.pm-dwork{color:var(--j-ink-3);font-style:italic}\
.pm-counts{display:flex;flex-wrap:wrap;gap:8px;margin:0 2px 12px}\
.pm-chip{padding:7px 12px;border-radius:999px;background:rgba(255,255,255,.08);border:1px solid rgba(255,255,255,.12);color:var(--j-ink-2);font:500 13px var(--j-font)}\
.pm-chip b{color:var(--j-ink);font-weight:700}\
.pm-srow{display:flex;align-items:center;gap:8px;padding:4px 0}\
.pm-tcard .pm-srow span{flex:1;min-width:0;display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}\
.pm-srow button{flex:0 0 auto;padding:6px 10px;border-radius:999px;font:600 12px var(--j-font);background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-tacts .pm-send.primary{background:var(--j-grad-aurora);color:#fff;border-color:transparent}\
.pm-tacts{display:flex;flex-wrap:wrap;gap:8px;margin-top:8px}\
.pm-tacts button{padding:8px 12px;border-radius:999px;font:600 13px var(--j-font);background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-tacts .pm-joy{background:var(--j-grad-aurora);color:#fff;border-color:transparent}\
.pm-dots{display:flex;justify-content:center;align-items:center;margin:0 0 2px}\
.pm-dots .pm-dotadd{margin-left:8px;width:26px;height:26px;padding:0;border-radius:50%;border:1px solid rgba(255,255,255,.25);background:rgba(255,255,255,.08);color:var(--j-ink);font:600 17px/1 var(--j-font);display:flex;align-items:center;justify-content:center}\
.pm-on-today .pm-dotadd{display:none}\
.pm-dots .pm-backspace{margin-left:8px;padding:5px 11px;border-radius:99px;border:1px solid rgba(255,255,255,.25);background:rgba(139,124,255,.3);color:var(--j-ink);font:600 12px/1 var(--j-font)}\
.pm-on-today .pm-backspace{display:none}\
.pm-etip{margin:6px 4px;color:var(--j-ink-2);font:400 13px/1.4 var(--j-font)}\
.pm-pick{position:fixed;left:14px;right:14px;top:44px;z-index:45;display:flex;align-items:center;gap:10px;padding:12px 14px;border-radius:16px;color:var(--j-ink);font:600 14px var(--j-font);background:rgba(20,22,60,.96)}\
.pm-pick span{flex:1}\
.pm-pick button{padding:8px 12px;border-radius:999px;border:1px solid rgba(255,255,255,.2);background:none;color:var(--j-ink);font:600 13px var(--j-font)}\
@keyframes pm-wig{0%,100%{transform:rotate(-1.2deg)}50%{transform:rotate(1.2deg)}}\
.pm-picking .pm-page:not(.pm-today) .p-app{animation:pm-wig .28s ease-in-out infinite}\
.pm-dots button{padding:8px 5px;border:0;background:none;display:block}\
.pm-dots i{display:block;width:7px;height:7px;border-radius:50%;background:var(--j-ink-2);opacity:.4}\
.pm-dots .on i{opacity:1;background:var(--j-ink)}\
.p-app.pm-group>i{display:grid;grid-template-columns:repeat(2,17px);grid-auto-rows:17px;gap:4px;padding:0;place-content:center;box-sizing:border-box}\
.p-app.pm-group>i>i{width:100%;height:100%;min-width:0;min-height:0;box-sizing:border-box;border:0;border-radius:5px;background:rgba(255,255,255,.14) center/cover no-repeat;font:700 8px var(--j-font);font-style:normal;color:var(--j-ink);backdrop-filter:none;overflow:hidden}\
.p-app.pm-group>i>i svg{width:10px;height:10px}\
.p-app.pm-group>i>i.has{color:transparent;background-color:transparent}\
.pm-gsheet{position:fixed;inset:0;z-index:30;display:grid;place-items:center}\
.pm-gscrim{position:absolute;inset:0;border:0;background:rgba(4,5,18,.72);backdrop-filter:blur(10px)}\
.pm-gbox{position:relative;width:min(86vw,360px);padding:18px 14px 20px;border-radius:26px;animation:pm-up .16s ease-out}\
.pm-gbox>b{display:block;text-align:center;font:600 17px var(--j-display);color:var(--j-ink);margin-bottom:14px}\
.pm-ggrid{display:grid;grid-template-columns:repeat(4,1fr);gap:14px 6px;max-height:50vh;overflow-y:auto}\
.pm-dtip{grid-column:1/-1;margin:10px 0 0;text-align:center;color:var(--j-ink-3);font:400 12px var(--j-font)}\
.p-app.pm-pin i{background:rgba(255,255,255,.1) center/cover no-repeat;font:700 20px var(--j-font);font-style:normal;color:var(--j-ink)}\
.p-app.web i.has,.pm-web-app i.has{background-size:cover;background-position:center;background-color:transparent!important;border-color:transparent;color:transparent!important}\
.p-app.pm-pin i.has{background-size:cover;background-position:center;background-color:transparent;border-color:transparent;color:transparent;backdrop-filter:none}\
.pm-getapp{flex:0 0 auto;margin:10px 18px 18px;padding:13px;border-radius:16px;border:1px solid var(--j-glass-edge);color:var(--j-ink);font:600 15px var(--j-font)}\
.pm-none{margin:24px;text-align:center;color:var(--j-ink-2);font:500 14px var(--j-font)}\
.p-msg{white-space:pre-wrap;overflow-wrap:anywhere}\
.p-compose input{min-width:0}.p-compose button{flex:none}\
.pm-form{display:flex;flex-direction:column;gap:10px;padding:14px;border-radius:var(--j-r-m);color:var(--j-ink)}\
.pm-form label{display:flex;flex-direction:column;gap:5px;font:600 12px var(--j-font);color:var(--j-ink-2)}\
.pm-form input,.pm-form select{padding:11px 12px;border-radius:10px;border:1px solid rgba(255,255,255,.14);background:rgba(0,0,0,.28);color:var(--j-ink);font:400 15px var(--j-font);min-width:0;-webkit-appearance:none;appearance:none}\
.pm-form input:focus,.pm-form select:focus{outline:2px solid rgba(124,108,255,.8);outline-offset:1px}\
.pm-btns{display:flex;gap:8px;justify-content:flex-end;flex-wrap:wrap}\
.pm-autopilot .pm-btns{justify-content:flex-start}.pm-pilot.on{border-color:var(--j-violet,#7c6cff)}.pm-pilot .pm-place span{display:block;-webkit-line-clamp:unset;font-weight:400}\
.pm-btns button,.pm-pc{padding:10px 14px;border-radius:10px;font:600 14px var(--j-font)}\
.pm-btns button:not(.primary),.pm-pc{background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-pc{text-align:left}\
.pm-place{display:flex;align-items:center;gap:8px;padding:8px 0;border-top:1px solid rgba(255,255,255,.08)}.pm-place span{flex:1;font-weight:600}.pm-place small{opacity:.7;font-size:12px}\
.pm-place button{padding:6px 10px;border-radius:8px;background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-hand summary{padding:10px 4px;opacity:.8;cursor:pointer}.pm-pair .pm-btns button{flex:1}\
.pm-note{margin:0;color:var(--j-ink);font:400 13px/1.4 var(--j-font)}\
.pm-form small{color:var(--j-ink-3);font:400 12px/1.45 var(--j-font)}\
.pm-hint{margin:0;color:var(--j-ink-3);font:400 13px/1.45 var(--j-font)}\
.pm-notif-btn{align-self:flex-start;padding:10px 14px;border-radius:10px;font:600 14px var(--j-font);background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-notif-btn.primary{background:var(--j-grad-aurora);color:#fff;border-color:transparent}\
.pm-setgrid{display:grid;grid-template-columns:1fr 1fr;gap:8px}\
.pm-setgrid button{padding:11px 10px;border-radius:12px;font:600 14px var(--j-font);text-align:left;background:rgba(255,255,255,.07);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.pm-setgrid button.wide{grid-column:1/-1;background:var(--j-grad-aurora);color:#fff;border-color:transparent}\
.pm-clock b{font-size:15px}\
.pm-busy{opacity:.6;pointer-events:none}\
.p-status .p-ai.on{display:none}\
#pine-root{-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}\
#pine-root input,#pine-root textarea,#pine-root .p-msg{-webkit-user-select:text;user-select:text}\
.p-screen .p-notes{flex:none;margin-top:8px}.p-notes .p-note{padding:6px 12px}.p-note .p-x{padding:8px 10px;margin:-8px -10px -8px 0;font-size:18px}.p-notes .p-note:nth-child(n+2){display:none}\
.p-note span{display:-webkit-box;-webkit-line-clamp:1;-webkit-box-orient:vertical;overflow:hidden}\
.pm-morenotes{flex:none;align-self:center;margin:4px auto 0;padding:2px 14px;border-radius:999px;border:1px solid rgba(255,255,255,.18);background:rgba(255,255,255,.08);color:var(--j-ink);font-size:12px}\
.pm-on-today .pm-morenotes{display:none}\
.p-note{touch-action:none}.p-note,[data-note]{cursor:pointer}.p-note:active:not(:has(button:active)),.pm-tcard[data-note]:active:not(:has(.pm-tacts:active)){filter:brightness(1.35)}\
.pm-newchat{align-self:center;flex:none;margin:0 auto 6px;padding:6px 14px;border-radius:999px;border:1px solid rgba(255,255,255,.18);background:transparent;color:inherit;opacity:.7;font-size:12px}\
.p-status{flex:0 0 auto;white-space:nowrap;overflow:hidden;height:auto;min-height:28px;padding-top:2px;padding-bottom:2px;line-height:1.5}\
.a-form.col input,.a-form.col select,.a-form label input,.a-form label select{flex:0 0 auto}\
.p-page-body>.a-search,.p-page-body>label.a-search{flex:0 0 auto}\
.p-dialer .p-key{touch-action:manipulation;-webkit-tap-highlight-color:transparent;user-select:none;-webkit-user-select:none;-webkit-touch-callout:none;transition:none}\
.p-dialer .p-key.pm-down{background:rgba(255,255,255,.24);transform:scale(.94)}\
.p-status>span{flex:none}\
.p-status>span:nth-child(2){flex:0 1 auto;min-width:0;overflow:hidden;text-overflow:ellipsis;padding:2px 4px 3px;margin:0 -4px;line-height:1.5}\
.p-app{min-width:0}\
.p-app span{max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
.p-toast{pointer-events:none}\
.p-compose .p-mic{background:rgba(255,255,255,.08);color:var(--j-ink);border:1px solid rgba(255,255,255,.12)}\
.p-compose .p-mic svg,.p-voice-opts svg{width:20px;height:20px}\
.p-compose .p-mic.on{background:var(--j-grad-aurora);color:#fff;border-color:transparent;animation:pm-pulse 1.2s ease-in-out infinite}\
@keyframes pm-pulse{0%,100%{box-shadow:0 0 0 0 rgba(124,108,255,.55)}50%{box-shadow:0 0 0 9px rgba(124,108,255,0)}}\
.p-voice-opts{display:flex;gap:6px;align-items:center}\
.p-voice-opts button{padding:5px 9px;border-radius:999px;font:600 12px var(--j-font);background:rgba(255,255,255,.06);color:var(--j-ink-3);border:1px solid rgba(255,255,255,.1);display:flex;align-items:center}\
.p-voice-opts button.on{color:var(--j-ink);background:rgb(var(--j-a) / .28);border-color:rgb(var(--j-a2) / .45)}\
.p-listening .p-sheet header .p-orb{animation:pm-pulse 1.2s ease-in-out infinite}";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiAction {
    /// Redraw with fresh battery, Wi-Fi and notifications.
    Refresh,
    OpenJoy,
    /// Start Joy's conversation over with an empty chat.
    ChatNew,
    /// `here`: the Joy Space screen the owner is looking at.
    /// `quiet`: asked out loud from the character in Joy Space; a plain answer shows (and is
    /// spoken) on the home screen, without opening Joy's chat.
    /// `aloud`: said out loud, and the answer will be spoken (see `pine_agent::stream`).
    Ask { text: String, #[serde(default)] here: Option<usize>, #[serde(default)] quiet: bool, #[serde(default)] aloud: bool },
    /// The page reports how long it was from the end of the owner's words to Joy's voice.
    Timed { wait: u64 },
    /// Settings > How fast Joy is: start counting afresh.
    SpeedClear,
    /// Change an app the owner made, in their words ("make the buttons bigger").
    MadeChange { id: String, #[serde(default)] text: String },
    MadeUndo { id: String },
    MadeShare { id: String },
    MadeRemove { id: String },
    /// Send a taught skill to a friend who has Joy.
    SkillShare { say: String, what: String },
    /// Show or fold the notifications that can wait.
    RestShow,
    /// Everything that can wait is not important.
    RestSkip,
    /// Whether Joy writes replies ahead of time (the owner's answer to her question, or the switch).
    Ahead { on: bool },
    /// Turn a kind of nudge off or back on (Settings, Joy goes first).
    FirstQuiet { kind: String, quiet: bool },
    Confirm { yes: bool },
    Open { app: String },
    Back,
    /// The phone's Home button while Joy is the home screen: whatever is open closes.
    Home,
    Dial { number: String },
    Hangup,
    JoinWifi { ssid: String },
    /// Take a notification off the home screen (its ×, or swiped away), by the card's number.
    Dismiss { id: u64 },
    /// A tap on a notification: open what it is about. `key` for the phone's own (the rundown's
    /// cards), `id` for the card on the home screen.
    NoteOpen { #[serde(default)] id: u64, #[serde(default)] key: String },
    /// A tap on one of Joy's message alerts: Messages, at that conversation.
    OpenChat { id: String },
    /// Connect Joy to JoyCreate on the owner's PC (Settings).
    JoyConnect { url: String, #[serde(default)] key: String, #[serde(default)] model: Option<String> },
    /// Look for JoyCreate on this network.
    JoyFind,
    JoyOff,
    /// Open the camera for JoyCreate's "Connect your phone" QR code.
    JoyScan,
    /// Forget one paired place (`pc` or `cloud`).
    JoyForget { kind: String },
    /// My plan: start Joy Wireless service on a plan.
    Activate { plan: String },
    /// My plan: apply the carrier's mobile data and VoLTE settings.
    SetupCarrier,
    /// A built-in app's button: one bus call, like `notes.save` (assets/apps.js in pine-shell).
    AppCall { method: String, #[serde(default)] args: Value },
    /// The drawer with every app installed on the phone (Android).
    AllApps,
    /// Open one of the phone's own apps by package name.
    Launch { package: String },
    /// Put one of the phone's apps on the home screen, or take it off again (press and hold).
    Pin { package: String, #[serde(default)] page: usize },
    /// Press and hold on a home screen tile or group: offer what can be done with it.
    TileMenu { key: String, #[serde(default)] name: String },
    /// Move a tile or group one screen back (-1) or forward (1).
    HomeMove { key: String, to: i32 },
    /// Joy Space: where the owner dragged tiles to (key -> floor x, z).
    HomeSpots { spots: std::collections::BTreeMap<String, [f32; 2]> },
    /// Put a tile or group on a new screen after the last one.
    HomeNew { key: String },
    /// Put a tile into a group (made if it doesn't exist yet).
    HomeGroup { key: String, group: String },
    /// Joy Space: an app dropped onto another app (a new group named for what they are) or onto a group.
    HomeJoin { key: String, onto: String },
    /// The Memory Garden: plant photos (files from the phone's picker, or base64 JPEGs), or take one out.
    GardenAdd { #[serde(default)] from: Vec<String>, #[serde(default)] b64: Vec<String> },
    GardenRemove { id: String },
    /// Invite a friend to visit: share a `joyspace-` link (made by the page) with any app.
    SpaceShare { link: String },
    /// Leave a friend's Joy Space.
    VisitEnd,
    HomeUngroup { key: String },
    /// Take a built-in or Joy Store tile off the home screen (it stays in All apps).
    HomeRemove { key: String },
    /// Put a built-in, Craft or Joy Store app (back) on the home screen, on screen `page`.
    HomeAdd { key: String, #[serde(default)] page: usize },
    /// Joy Space: a screen's name, its world, and the character in the middle.
    ScreenName { page: usize, #[serde(default)] name: String },
    ScreenTheme { page: usize, theme: String },
    SetAvatar { name: String },
    SetOutfit { slot: String, #[serde(default)] item: String },
    /// Shake the phone: this screen's apps float back onto their rings.
    HomeTidy { page: usize },
    /// Joy Space or the regular screens (rows of apps), from the + menu.
    HomeStyle { classic: bool },
    /// Press and hold on a built-in or Joy Store app in All apps: Open, and Add to / Remove from home.
    KeyMenu { key: String, #[serde(default)] name: String },
    GroupRename { name: String, to: String },
    GroupDissolve { name: String },
    /// Rundown: clear one of the phone's notifications by its key.
    NoteDone { key: String },
    /// Rundown: say who handles one notification: "mine", "joy", "skip" (not important) or "" (undecided).
    Sort { key: String, #[serde(default)] to: String },
    /// Rundown: the owner approved Joy's reply (as edited): send it through the notification's own reply.
    DraftSend { key: String, #[serde(default)] text: String },
    /// Rundown: have Joy write its reply again.
    DraftAgain { key: String },
    /// Joy's email card: the owner approved it, so the PC sends it from the owner's account.
    MailSend { to: String, #[serde(default)] subject: String, #[serde(default)] body: String },
    /// Joy's email card: open it in the phone's mail app instead.
    MailOpen { #[serde(default)] to: String, #[serde(default)] subject: String, #[serde(default)] body: String },
    /// Joy's email card: don't send it.
    MailDrop { #[serde(default)] to: String, #[serde(default)] subject: String, #[serde(default)] body: String },
    /// Rundown: the owner's answer to a step ATOM is waiting on.
    AtomAnswer { ask: u64, allow: bool },
    /// Rundown: clear every notification marked not important from the phone.
    SkipClear,
    /// Rundown or Joy's Done card: take a finished ATOM job off the list.
    AtomDone { id: String },
    /// Take a saved job off the list, so it isn't done when the PC is back.
    LaterDrop { id: u64 },
    /// Open a web link in the phone's browser (a Done card's Open).
    Link { url: String },
    /// Hand some text to Android's share sheet (a Done card's Share).
    ShareOut { text: String },
    /// A Done card's Share for something the PC made: make a private Joy Share link, then the share sheet.
    JoyShare { open: String, #[serde(default)] kind: String, #[serde(default)] name: String },
    /// A Done card's Share for a file: the ways to share it (Joy Share link, web link, the file itself).
    ShareMenu { id: String },
    /// Close the Share choices card.
    ShareMenuClose,
    /// Open a file the phone saved from the PC, in the phone's app for it.
    OpenSaved { app: String, path: String },
    /// Hand a file in the phone's Files to another app (text, email, WhatsApp...).
    SendFile { path: String, name: String },
    /// Open a group's sheet on the home screen (Back closes it).
    GroupOpen { name: String },
    /// Press and hold on one of the phone's apps: offer what can be done with it.
    AppMenu { package: String },
    /// All apps: look for an app the phone doesn't have yet in Google Play.
    GetApp { #[serde(default)] name: String },
    /// Settings: open Android's page for letting PineOS see notifications.
    NotifAccess,
    /// Settings > Phone settings: one of the phone's own settings screens ("date", "display", ...).
    PhoneSettings { page: String },
    /// Settings > About and feedback: write to the Joy team about a problem (opens the phone's email).
    Feedback,
    /// Settings > Phone's own AI (Android): "get" (download the model), "get_cell" (also on
    /// mobile data), "stop" or "remove"; "get_mini", "get_mini_cell" and "remove_mini" for the
    /// tuned model that picks quick jobs.
    PhoneAi { op: String },
    /// Settings > Where Joy thinks: quick jobs done on the phone itself, on or off.
    QuickPhone { on: bool },
    /// Settings > Stay linked (Android): keep the link to the PC up with the screen off.
    StayLinked { on: bool },
    /// Settings > What Joy did: take back one thing Joy did (by its entry id).
    JoyUndo { id: u64 },
    /// Settings > What Joy remembers: forget one fact.
    MemoryForget { id: u64 },
    /// Settings > Routines and skills: delete one, or pause it / turn it back on.
    RoutineRemove { id: u64 },
    RoutinePause { id: u64, on: bool },
    /// Settings > Joy in other apps: take an app off Joy's list, or open the phone's switch for it.
    HandsForbid { app: String },
    HandsSetup,
    /// Autopilot: Joy answers calls, texts and email until the owner stops it (or `until`: "1 hour").
    AutopilotOn { #[serde(default)] until: String, #[serde(default)] name: Option<String>, #[serde(default)] note: Option<String> },
    AutopilotOff,
    /// Joy talks to callers on JoyCreate's phone line.
    AutopilotVoice { on: bool, #[serde(flatten)] set: Value },
    /// Dials the carrier's code that sends declined calls to that line, or stops it.
    AutopilotForward { on: bool, #[serde(flatten)] set: Value },
    /// Settings > Autopilot: who and what Joy answers (kept for next time).
    AutopilotSet { #[serde(flatten)] set: Value },
}

#[derive(Default)]
pub struct MobileShell {
    pub page: Option<Page>,
    pub chat: Option<Vec<Line>>,
    /// The conversation while Joy is closed, so it is there when she is opened again.
    chat_kept: Option<Vec<Line>>,
    pub toast: Option<String>,
    /// The phone's notifications just taken off the home screen (by `note_id`), and when.
    dismissed: Vec<(u64, std::time::Instant)>,
    /// Whether the phone lets PineOS see its notifications (None: not a phone).
    phone_notes: Option<bool>,
    /// The phone's notifications as last read, for the rundown screen.
    phone_items: Vec<PhoneNote>,
    /// Who handles each notification on the rundown, by its key. Read from disk on first use.
    triage: Option<std::collections::HashMap<String, String>>,
    /// What Joy wrote for the items it is handling, by notification key. Filled in from a background thread.
    drafts: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Draft>>>,
    toast_seen: bool,
    /// Result of the last Joy settings action, shown under the form.
    joy_note: Option<String>,
    /// The app Joy was called up on top of, for the request being asked (Android).
    over: Option<String>,
    /// The notifications that can wait are unfolded on the rundown.
    rest_open: bool,
    /// The app made by the owner that is open (`made.rs`).
    made_open: Option<String>,
    /// An app or skill from a friend, waiting for the owner's yes.
    offered: Option<Offer>,
    /// The last thing Joy was asked to do, for "keep that as a skill".
    last_job: Option<String>,
    /// Gateways found by "Find my PC".
    joy_found: Vec<String>,
    /// Keys of the phone's notifications already seen, so a new text from someone can start a
    /// "when Mom texts" routine once. None until the first look (what's there then isn't new).
    heard_keys: Option<std::collections::HashSet<String>>,
    /// "All apps" drawer: (name, package) of the phone's own apps, while open.
    drawer: Option<Vec<(String, String)>>,
    /// Phone apps kept on the home screen: (name, package). Read from disk on first use.
    pins: Option<Vec<(String, String)>>,
    /// The press-and-hold menu for one phone app: (name, package).
    menu: Option<(String, String)>,
    /// The press-and-hold menu for a home screen tile: (key, name).
    tile_menu: Option<(String, String)>,
    /// The press-and-hold menu for a built-in or Joy Store app in All apps: (key, name).
    key_menu: Option<(String, String)>,
    /// Joy Store apps the phone has (for All apps), from the last screen drawn.
    store_tiles: Vec<pine_apps::market::Tile>,
    /// Jobs handed to ATOM on the PC, newest first. Read from disk on first use.
    atom: Option<Vec<AtomTask>>,
    atom_checked: Option<std::time::Instant>,
    /// What the PC last said about each unfinished ATOM job, from the background check: (id, status JSON).
    atom_news: std::sync::Arc<std::sync::Mutex<Option<Vec<(String, Value)>>>>,
    /// A forecast fetched in the background, waiting to be stored.
    weather_news: std::sync::Arc<std::sync::Mutex<Option<Value>>>,
    weather_tried: Option<std::time::Instant>,
    /// A background check of ATOM's jobs is on its way.
    atom_busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Joy's chat was open at the last screen update (its Done cards are added when it opens).
    atom_chat_open: bool,
    /// The group whose sheet is open on the home screen.
    open_group: Option<String>,
    /// Which screen each tile is on and the groups. Read from disk on first use.
    home: Option<crate::home::Home>,
    /// Something for Joy Space to show once (ATOM walking to an app Joy used, going to a
    /// screen): JSON with a `seq` (when it was made, Unix ms) so the page plays it only once.
    cue: Option<Value>,
    /// Visiting a friend's Joy Space: their `joyspace-` link.
    visit: Option<String>,
}

/// The phone's own apps, by name. In a preview (no phone around the page)
/// a few samples stand in so the drawer can be seen and tested.
/// Apps that are not on the home screen until the owner puts them there (the Craft apps).
fn extra_tile(key: &str) -> bool {
    key.strip_prefix("app:").is_some_and(|id| pine_shell::SUITE.iter().any(|a| a.0 == id))
}

/// The home screen app a Joy tool belongs to, and what ATOM says there: ("app:weather", "Checked Weather").
fn used_app(tool: &str) -> Option<(String, String)> {
    let (app, verb) = tool.split_once('.')?;
    let id = match app { "power" | "wifi" | "bluetooth" | "system" => "settings", "apps" => "store", a => a };
    pine_shell::home_apps().iter().chain(pine_shell::SUITE).find(|i| i.0 == id)?;
    let looked = ["now", "find", "list", "today", "get", "read", "open", "search", "battery", "scan", "view", "status", "forecast", "show", "next"].iter().any(|v| verb.starts_with(v));
    let verb = if looked { "Checked" } else if ["eval", "convert", "timer", "launch", "run"].iter().any(|v| verb.starts_with(v)) { "Used" } else { "Updated" };
    Some((format!("app:{id}"), format!("{verb} {}", pine_shell::app_label(id))))
}

fn and_list(names: &[&str]) -> String {
    match names { [] => String::new(), [a] => a.to_string(), [a, b] => format!("{a} and {b}"), [rest @ .., last] => format!("{} and {last}", rest.join(", ")) }
}
fn or_list(names: &[&str]) -> String {
    match names { [] => String::new(), [a] => a.to_string(), [rest @ .., last] => format!("{} or {last}", rest.join(", ")) }
}

fn phone_apps() -> Result<Vec<(String, String)>, String> {
    let Some(p) = pine_hal::host::installed() else {
        return Ok([("Camera", "sample.camera"), ("Maps", "sample.maps"), ("Music", "sample.music"), ("Photos", "sample.photos")]
            .iter().map(|(n, p)| (n.to_string(), p.to_string())).collect());
    };
    let v = p.call("apps.list", Value::Null)?;
    Ok(v.as_array().into_iter().flatten().filter_map(|a| Some((a["name"].as_str()?.to_string(), a["package"].as_str()?.to_string()))).collect())
}

/// A menu button that sends one action (`data-send`), optionally with the group name box's text.

fn send_btn(label: &str, action: Value, input: Option<&str>, primary: bool) -> String {
    format!("<button class=\"pm-send{}\" data-send=\"{}\"{}>{}</button>", if primary { " primary" } else { "" }, esc(&action.to_string()),
        input.map(|f| format!(" data-input=\"{f}\"")).unwrap_or_default(), esc(label))
}

fn pins_path() -> std::path::PathBuf { pine_core::runtime_dir().join("pins.json") }

fn load_pins() -> Vec<(String, String)> {
    std::fs::read(pins_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn launch(package: &str) -> Result<(), String> {
    match pine_hal::host::installed() {
        Some(p) => p.call("apps.open", json!({ "package": package })).map(|_| ()),
        None => Err("That app opens on a real phone.".into()),
    }
}

/// A job handed to ATOM, the autonomous worker in JoyCreate on the owner's PC.
#[derive(Clone, Debug, serde::Serialize, Deserialize)]
struct AtomTask {
    id: String, request: String, #[serde(default)] status: String, #[serde(default)] summary: String, #[serde(default)] waiting_on: Option<String>,
    /// Joy's chat has shown the Done card for it (so it is said once, even after a restart).
    #[serde(default)] told: bool,
    /// The step ATOM is waiting on, when this phone may answer it: (question id, what ATOM wants to do).
    #[serde(skip)] ask: Option<(u64, String)>,
    /// What it made, as the PC lists it: documents, images, videos, pages, apps, posts.
    #[serde(default)] made: Vec<MadeItem>,
    /// What of it the phone saved into its own Files by itself: (name, path inside Files).
    #[serde(default)] saved: Vec<(String, String)>,
    /// What it made is gone from the PC (and was never saved on the phone): the card says so, with no Open.
    #[serde(default)] gone: bool,
    /// The phone showed a notification that it finished (while PineOS was off screen).
    #[serde(default)] pinged: bool,
}

/// One thing an ATOM job made. `open` is a path on the gateway (`/made/...`, `/apps/...`), when it can be opened.
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
struct MadeItem { #[serde(default)] kind: String, #[serde(default)] name: String, #[serde(default)] open: Option<String> }

/// A made thing's link on the phone: the gateway's address plus its path.
fn made_url(base: Option<&str>, m: &MadeItem) -> Option<String> {
    let open = m.open.as_deref()?.trim();
    if open.starts_with("https://") || open.starts_with("http://") { return Some(open.to_string()) }
    if !open.starts_with('/') || open.contains("..") { return None }
    Some(format!("{}{open}", base?.trim_end_matches('/')))
}

/// The phone's Files folder (the same one the Files, Writer, Sheets... apps use).
fn files_root() -> std::path::PathBuf { pine_apps::files::root_dir(&pine_apps::store::data_dir()) }

/// The phone's own app for a file, by its name: documents in Writer, and so on.
fn app_for(name: &str) -> Option<&'static str> {
    let p = std::path::Path::new(name);
    if pine_apps::docx::Format::of(p).is_some() { Some("writer") }
    else if pine_apps::xlsx::Format::of(p).is_some() { Some("sheets") }
    else if pine_apps::pdf::is_pdf(p) { Some("pdf") }
    else if pine_apps::slides::is_deck(p) { Some("slides") }
    else if pine_apps::layout::is_layout(p) { Some("layout") }
    else { None }
}

/// Brings what a finished job made from the PC into the phone's Files, so it is on the
/// phone without a trip to the PC: (name, path inside Files) for each, or why not.
fn save_made(base: Option<&str>, made: &[MadeItem]) -> (Vec<(String, String)>, Option<String>) {
    let (mut saved, mut why) = (Vec::new(), None);
    for m in made.iter().filter(|m| m.open.as_deref().is_some_and(|o| o.starts_with("/made/"))).take(5) {
        let Some(url) = made_url(base, m) else { continue };
        let name = if m.name.trim().is_empty() { pine_apps::net::unpercent(url.rsplit('/').next().unwrap_or("file")) } else { m.name.clone() };
        match pine_apps::net::get_bytes(&url).and_then(|b| pine_apps::files::save_from_pc(&files_root(), &name, &b)) {
            Ok(rel) => saved.push((m.name.clone(), rel)),
            Err(e) => why = Some(e),
        }
    }
    (saved, why)
}

/// Why a file from the PC couldn't be got, in plain words.
fn fetch_trouble(e: &str) -> (String, bool) {
    let l = e.to_lowercase();
    if l.contains("404") || l.contains("410") || l.contains("not found") {
        ("That file isn't on your PC any more, so it can't open. Ask Joy to make it again if you still need it.".into(), true)
    } else if l.contains("502") || l.contains("503") || l.contains("504") || l.contains("couldn't reach") || l.contains("connection") || l.contains("timed out") || l.contains("dns") {
        ("I can't reach your PC. Open JoyCreate on your PC, then tap Open again.".into(), false)
    } else {
        (format!("I couldn't get it from your PC. {e}"), false)
    }
}

fn kind_word(kind: &str) -> &str {
    match kind { "document" | "spreadsheet" | "presentation" | "page" | "image" | "video" | "app" | "post" => kind, "audio" => "recording", _ => "file" }
}

/// ATOM names a step by its tool ("os:email_send: to ..."). Say it in plain words.
fn plain_step(what: &str) -> String {
    let what = what.trim();
    let (tool, rest) = what.split_once(": ").map(|(t, r)| (t, r.trim())).unwrap_or((what.trim_end_matches(':'), ""));
    let is_id = !tool.is_empty() && !tool.contains(' ') && (tool.contains(':') || tool.contains('_'))
        && tool.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ':' | '.' | '-'));
    if !is_id { return what.to_string() }
    let name = tool.rsplit(':').next().unwrap_or(tool);
    let has = |w: &str| name.split(['_', '-', '.']).any(|p| p == w);
    let words = if has("email") || has("mail") { "send an email".to_string() }
        else if has("delete") || has("remove") { "delete something on your PC".into() }
        else if has("write") || has("save") { "save a file on your PC".into() }
        else if has("shell") || has("command") || has("exec") || has("run") { "run a command on your PC".into() }
        else if has("browser") || has("url") || has("web") { "open a web page".into() }
        else if has("calendar") || has("event") { "change your calendar".into() }
        else { format!("do this on your PC: {}", name.replace(['_', '-', '.'], " ")) };
    if rest.is_empty() { words } else { format!("{words}: {rest}") }
}

fn finished(status: &str) -> bool { matches!(status, "done" | "failed" | "unknown") }

/// Web links in what ATOM said, in order, without repeats.
fn links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']')) {
        let Some(i) = w.find("https://").or_else(|| w.find("http://")) else { continue };
        let u = w[i..].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '`']);
        if u.len() > 10 && !out.iter().any(|o| o == u) { out.push(u.to_string()) }
    }
    out
}

/// Whether a job asked ATOM to make something (a document, app, page, video,
/// image, agent, post...), as opposed to a question or an errand.
fn made_something(request: &str) -> bool {
    let l = format!(" {} ", request.to_lowercase());
    let verbs = [" make ", " create ", " build ", " write ", " design ", " draft ", " generate ", " record ", " produce ", " film ", " draw ", " compose ", " put together "];
    let things = ["doc", "document", "report", "letter", "app", "website", "site", "page", "landing", "video", "image", "picture", "photo", "logo", "flyer", "poster", "agent", "bot", "post", "blog", "article", "song", "presentation", "slides", "deck", "spreadsheet", "plan", "story", "book"];
    verbs.iter().any(|v| l.contains(v)) && l.split(|c: char| !c.is_alphanumeric()).any(|w| things.iter().any(|t| w == *t || w.strip_suffix('s') == Some(*t)))
}

fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n).collect::<String>().trim_end().to_string() + "…" }
}

/// Joy's chat card for a finished ATOM job: what was asked, what ATOM said, and Open / Share / Got it.
fn done_line(t: &AtomTask) -> Line {
    let ask = short(&t.request, 80);
    let (title, mut text) = match t.status.as_str() {
        "done" => (format!("Done: {ask}"), t.summary.trim().to_string()),
        "failed" => (format!("ATOM couldn't finish: {ask}"), t.summary.trim().to_string()),
        _ => (format!("ATOM lost track of: {ask}"), "JoyCreate on your PC restarted while it was working. Ask again if you still want it.".to_string()),
    };
    let mut buttons = Vec::new();
    // What the PC says the job made comes first: each opens on the phone.
    let base = joy::gateway_base();
    let made: Vec<(&MadeItem, Option<String>)> = t.made.iter().map(|m| (m, made_url(base.as_deref(), m))).collect();
    let openable: Vec<&(&MadeItem, Option<String>)> = made.iter().filter(|(m, u)| u.is_some() && (!t.gone || t.saved.iter().any(|(n, _)| n == &m.name))).collect();
    for (m, u) in openable.iter().take(3) {
        let label = if openable.len() == 1 { "Open".to_string() } else { format!("Open {}", short(&m.name, 22)) };
        // Already saved on the phone: opens from there, in the phone's own app (no Office account, no PC needed).
        if let Some((_, rel)) = t.saved.iter().find(|(n, _)| n == &m.name) {
            let app = app_for(rel).unwrap_or("files");
            buttons.push((label, json!({ "type": "open_saved", "app": app, "path": rel }).to_string()));
            continue;
        }
        // Documents open in the phone's own Writer (no Office account); the rest in the phone's app for them.
        let from_pc = m.open.as_deref().is_some_and(|o| o.starts_with("/made/"));
        let app = if from_pc { app_for(&m.name) } else { None };
        if let Some(app) = app {
            buttons.push((label, json!({ "type": "app_call", "method": format!("{app}.fetch"), "args": { "url": u, "name": m.name } }).to_string()));
        } else {
            buttons.push((label, json!({ "type": "link", "url": u }).to_string()));
        }
    }
    if !made.is_empty() {
        let names: Vec<String> = made.iter().take(4).map(|(m, _)| format!("{} ({})", short(&m.name, 40), kind_word(&m.kind))).collect();
        if !text.is_empty() { text.push_str("\n\n") }
        text.push_str(&format!("{}: {}", if t.id.starts_with("share:") { "Got" } else { "Made" }, names.join(", ")));
        if made.iter().any(|(m, _)| m.kind == "post") { text.push_str("\nPosts wait for your OK on the Social page in JoyCreate.") }
        if t.gone && t.saved.is_empty() { text.push_str("\nIt isn't on your PC any more.") }
        if !t.saved.is_empty() {
            let at: Vec<&str> = t.saved.iter().take(4).map(|(_, rel)| rel.as_str()).collect();
            text.push_str(&format!("\nSaved on your phone: {}", at.join(", ")));
        }
    }
    let urls = if openable.is_empty() { links(&t.summary) } else { Vec::new() };
    for (n, u) in urls.iter().take(2).enumerate() {
        buttons.push((if n == 0 { "Open".to_string() } else { "Open link 2".to_string() }, json!({ "type": "link", "url": u }).to_string()));
    }
    if t.status == "done" && (!made.is_empty() || !urls.is_empty() || made_something(&t.request)) {
        if urls.is_empty() && openable.is_empty() && made.iter().all(|(m, _)| m.kind != "post") {
            if !text.is_empty() { text.push_str("\n\n") }
            text.push_str("You'll find it in JoyCreate on your PC.");
        }
        let mut share = format!("{}\n\n{}", t.request.trim(), short(&t.summary, 400));
        for (m, u) in openable.iter().take(3) { share.push_str(&format!("\n{}: {}", m.name, u.as_deref().unwrap_or(""))) }
        // A file: Share offers the ways (a Joy Share link, a web link, the file itself). Otherwise the words and links.
        if made.iter().any(|(m, _)| m.open.as_deref().is_some_and(|o| o.starts_with("/made/"))) || !t.saved.is_empty() {
            buttons.push(("Share".to_string(), json!({ "type": "share_menu", "id": t.id }).to_string()));
        } else {
            buttons.push(("Share".to_string(), json!({ "type": "share_out", "text": share.trim() }).to_string()));
        }
    }
    buttons.push(("Got it".to_string(), json!({ "type": "atom_done", "id": t.id }).to_string()));
    Line::Done { title, text, buttons }
}

/// The ways to share what a job made: a Joy Share link (Joy users, private, straight from the PC),
/// a web link anyone opens in a browser (served by the PC while JoyCreate runs), or the file itself.
fn share_menu(t: &AtomTask) -> Option<Line> {
    let base = joy::gateway_base();
    let m = t.made.iter().find(|m| m.open.as_deref().is_some_and(|o| o.starts_with("/made/")));
    let saved = m.and_then(|m| t.saved.iter().find(|(n, _)| n == &m.name)).or(t.saved.first());
    let name = m.map(|m| m.name.clone()).or_else(|| saved.map(|(n, _)| n.clone()))?;
    let mut buttons = Vec::new();
    let mut text = String::from("How do you want to share it?");
    if let Some(m) = m.filter(|_| !t.id.starts_with("share:")) {
        buttons.push(("Joy Share link".to_string(), json!({ "type": "joy_share", "open": m.open, "kind": m.kind, "name": m.name }).to_string()));
        text.push_str("\nJoy Share link: for people with Joy, private, straight from your PC.");
        // A web address only works for others when the PC is reached by its public name.
        if let Some(u) = made_url(base.as_deref(), m).filter(|u| u.starts_with("https://") && !u.contains("://192.168.") && !u.contains("://10.") && !u.contains("localhost")) {
            buttons.push(("Web link".to_string(), json!({ "type": "share_out", "text": format!("{name}, made with Joy:\n{u}") }).to_string()));
            text.push_str("\nWeb link: anyone opens it in a browser while JoyCreate runs on your PC.");
        }
    }
    if let Some((n, rel)) = saved {
        buttons.push(("Send the file".to_string(), json!({ "type": "send_file", "path": rel, "name": n }).to_string()));
        text.push_str("\nSend the file: attach it to a text, email or chat app.");
    }
    if buttons.is_empty() { return None }
    buttons.push(("Not now".to_string(), json!({ "type": "share_menu_close" }).to_string()));
    Some(Line::Done { title: format!("Share {}", short(&name, 60)), text, buttons })
}

/// What the owner chose on Joy's email card.
enum MailKind { Send, Open, Drop }

fn chat_path() -> std::path::PathBuf { pine_core::runtime_dir().join("chat.json") }
/// Joy's first words on a phone that isn't connected to JoyCreate yet.
fn welcome(ios: bool) -> String {
    let mut t = String::from("Hi, I'm Joy! Right now I'm working on this phone only, so I can help with the basics: \
        calls, texts, alarms, notes, your calendar and more. Just ask.\n\n\
        To get all of me, connect me to JoyCreate: in JoyCreate on your PC or in the cloud, open Connect your phone. \
        Then come back here, go to Settings, then Joy, and tap Scan the code.");
    if !ios {
        t.push_str("\n\nNo internet? In Settings, Phone's own AI downloads a small Joy that answers right on this phone.");
    }
    t
}

fn load_chat() -> Vec<Line> { std::fs::read(chat_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

fn atom_path() -> std::path::PathBuf { pine_core::runtime_dir().join("atom.json") }
fn load_atom() -> Vec<AtomTask> { std::fs::read(atom_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
fn save_atom(t: &[AtomTask]) { let _ = std::fs::write(atom_path(), serde_json::to_vec(t).unwrap_or_default()); }

/// A Joy Share link anywhere in a message: the long `joyshare-...` kind, or a short
/// `https://<host>/s/<code>` one (the sharer's PC looks the code up).
fn share_link(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')'))
        .map(|w| w.trim_end_matches(['.', ',', ';', '!', '?']))
        .find_map(|w| if w.starts_with("joyshare-") && w.len() > 20 { Some(w.to_string()) } else { short_share(w) })
}

/// `https://joy.example.io/s/k7Pq2xA9` (or without `https://`) as a full https link.
fn short_share(w: &str) -> Option<String> {
    let rest = w.strip_prefix("https://").unwrap_or(w);
    let (host, code) = rest.split_once("/s/")?;
    let host_ok = host.contains('.') && !host.contains('/') && !host.contains('@')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    let code_ok = (6..=16).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphanumeric());
    (host_ok && code_ok && !w.starts_with("http://")).then(|| format!("https://{}/s/{code}", host.to_lowercase()))
}

/// URL-safe base64 without padding, as Joy Share links use.
fn b64url(t: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> { Some(match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'-' => 62, b'_' => 63, _ => return None } as u32) };
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for &c in t.trim_end_matches('=').as_bytes() {
        acc = (acc << 6) | val(c)?; bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    Some(out)
}

/// The name a Joy Share link carries (its `n`), to say what is coming before it arrives.
fn share_name(link: &str) -> Option<String> {
    let raw = b64url(link.strip_prefix("joyshare-")?)?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    v["n"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(|n| short(n, 60))
}

/// "Ask ATOM to ...", "have ATOM ...", "ATOM, ...": the job in the owner's words.
/// "Make me an app that tracks my flower orders": a job for App Builder on the PC, worded so
/// ATOM builds it and puts it in the Joy Store, where it shows up on this phone (Stage 5).
fn app_request(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches(['.', '!']);
    let l = t.to_lowercase();
    let l = l.strip_prefix("joy, ").or_else(|| l.strip_prefix("joy ")).unwrap_or(&l).to_string();
    let lead = ["make me an app", "build me an app", "make an app", "build an app", "create an app", "create me an app", "can you make me an app", "can you build me an app", "i want an app", "i need an app"];
    let p = lead.iter().find(|p| l.starts_with(**p))?;
    let what = l[p.len()..].trim();
    if what.len() < 4 { return None }
    Some(format!("Build an app in App Builder: an app {what}. Keep it simple and easy to use on a phone. When it works, publish it to my Joy Store so it shows up on my phone."))
}

/// A job for the PC while it can't be reached.
const SAVED_FOR_PC: &str = "I can't reach your PC right now, so I saved that job. I'll start it when your PC is back and tell you here. It's in My day if you change your mind.";

fn for_atom(text: &str) -> Option<String> {
    let t = text.trim();
    let l = t.to_lowercase();
    ["ask atom to ", "ask atom ", "have atom ", "tell atom to ", "tell atom ", "get atom to ", "atom, ", "atom: ", "atom please ", "hand to atom: ", "hand this to atom: ",
     "on my pc, ", "on my pc: ", "on my pc ", "on my computer, ", "on my computer ", "use my pc to ", "ask my pc to ", "have my pc "].iter()
        .find_map(|p| l.strip_prefix(p).and_then(|_| t.get(p.len()..)))
        .map(|r| r.trim().to_string()).filter(|r| r.len() > 2)
}

fn triage_path() -> std::path::PathBuf { pine_core::runtime_dir().join("triage.json") }
fn load_triage() -> std::collections::HashMap<String, String> { std::fs::read(triage_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
fn save_triage(t: &std::collections::HashMap<String, String>) { let _ = std::fs::write(triage_path(), serde_json::to_vec(t).unwrap_or_default()); }

/// Joy's work on one notification: a reply to approve, or a short take when it can't be answered from here.
#[derive(Clone, Default)]
struct Draft { state: &'static str, text: String }

/// A short id for a notification's reply box.
fn box_id(key: &str) -> String { format!("pm-dr-{:x}", key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))) }

/// A number for one of the phone's notifications that stays the same while others come and go
/// (the page may show a slightly older list than ours). Above any id Joy's own notes get, and exact in JavaScript.
fn note_id(key: &str) -> u64 { (key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) >> 12) | 1 << 52 }

/// Open one of the phone's notifications as a tap in the shade would: the very chat, email or
/// call it is about. When it has nothing to open, its app opens instead.
fn open_note(n: &PhoneNote) -> Result<(), String> {
    match pine_hal::host::installed() {
        Some(p) => match p.call("notifications.open", json!({ "key": n.key })) {
            Err(_) if !n.package.is_empty() => launch(&n.package),
            r => r.map(|_| ()),
        },
        // No phone (the test page): note what would have opened next to the stand-in file.
        None => std::env::var("PINEOS_TEST_NOTES").map_err(|e| e.to_string())
            .and_then(|f| std::fs::write(f + ".opened", &n.key).map_err(|e| e.to_string())),
    }
}

#[derive(Clone)]
struct PhoneNote { key: String, app: String, title: String, text: String, package: String, category: String, reply: bool }

/// What the phone is showing in its notification shade: (allowed, items). None when there is no phone.
/// Whether words said with an app of the owner's open ask for a change to it.
fn changes_app(text: &str) -> bool {
    let l = text.trim().to_lowercase();
    ["make ", "change ", "add ", "remove ", "take out ", "move ", "rename ", "turn ", "put ", "show ", "hide ", "fix ", "use ", "let me ", "sort ", "can you make ", "can you add ", "i want "].iter().any(|v| l.starts_with(v))
}

/// Why an app couldn't be built or changed, in the owner's words.
fn made_why(e: &str) -> String {
    if e.contains("Connect Joy") || e.contains("JoyCreate connection") { "I build apps with the AI on your PC, and Joy isn't connected to it yet. Connect Joy to JoyCreate in Settings first.".into() }
    else if e.contains("not with") { e.to_string() }
    else { format!("I build apps with the AI on your PC, and it didn't answer: {e}") }
}

/// Something a friend sent that Joy adds only after a yes.
#[derive(Debug, Clone)]
enum Offer { App(crate::made::Made), Skill(String, String) }

/// What a notification is: a call, a text, an email, a calendar reminder, or something else.
fn note_kind(n: &PhoneNote) -> &'static str {
    let (c, p) = (n.category.as_str(), n.package.as_str());
    if c == "call" || c == "missed_call" || p.contains("dialer") || p.contains("incallui") || p.contains("telecom") { "call" }
    else if c == "email" || p.contains("gm") && p.contains("google") || p.contains("mail") || p.contains("outlook") { "email" }
    else if c == "msg" || p.contains("messag") || p.contains("mms") || p.contains("whatsapp") || p.contains("telegram") || p.contains("signal") { "text" }
    else if c == "event" || c == "reminder" || p.contains("calendar") { "event" }
    else { "other" }
}

/// Whether a notification needs the owner: a call, a reminder, or a message from a person
/// that can be answered. Offers, codes and news can wait. A first cut by its looks alone;
/// the owner's own sorting always wins.
fn needs_you(n: &PhoneNote, kind: &str) -> bool {
    let t = format!("{} {}", n.title, n.text).to_lowercase();
    let noise = ["% off", "sale ends", "unsubscribe", "verification code", "your code is", "promo", "deal of", "limited time", "newsletter"];
    if n.category == "promo" || n.category == "recommendation" || n.category == "social" && !n.reply || noise.iter().any(|w| t.contains(w)) { return false }
    match kind { "call" | "event" => true, "text" | "email" => true, _ => n.reply }
}

fn phone_notifications() -> Option<(bool, Vec<PhoneNote>)> {
    let v = match pine_hal::host::installed() {
        Some(p) => p.call("notifications.list", Value::Null).ok()?,
        // No phone (the test page): a file can stand in for the notification shade.
        None => serde_json::from_slice(&std::fs::read(std::env::var("PINEOS_TEST_NOTES").ok()?).ok()?).ok()?,
    };
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    let items = v["items"].as_array().into_iter().flatten()
        .map(|n| PhoneNote { key: s(&n["key"]), app: s(&n["app"]), title: s(&n["title"]), text: s(&n["text"]), package: s(&n["package"]), category: s(&n["category"]), reply: n["reply"] == true }).collect();
    Some((v["enabled"] == true, items))
}

/// "What did I miss?": read out the phone's notifications. Answered on the phone; nothing leaves it.
fn missed(text: &str) -> Option<String> {
    let l = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    // Loose on purpose: a stray letter or extra word must not send this question on to the
    // assistant, which could answer it from the owner's text messages instead.
    if !["what did i miss", "what have i missed", "did i miss anything", "my notifications", "any notifications", "new notifications", "catch me up"].iter().any(|p| l.contains(p)) { return None }
    let (on, items) = phone_notifications()?;
    if !on { return Some("I can't see your phone's notifications yet. Turn on \"Phone notifications\" in Settings and I'll keep you posted.".into()) }
    if items.is_empty() { return Some("Nothing new. You're all caught up.".into()) }
    let mut out = format!("You have {} notification{}:", items.len(), if items.len() == 1 { "" } else { "s" });
    for n in items.iter().take(8) {
        let what = [n.title.as_str(), n.text.as_str()].iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(": ");
        out.push_str(&format!("\n{}: {}", n.app, what.chars().take(140).collect::<String>()));
    }
    if items.len() > 8 { out.push_str(&format!("\nand {} more.", items.len() - 8)) }
    Some(out)
}

/// Jobs Joy hands straight to the phone's own apps: directions and music.
/// Returns the platform call and what Joy says. Only on a real phone.
fn handoff(text: &str) -> Option<(&'static str, Value, String)> {
    pine_hal::host::installed()?;
    let t = text.trim().trim_end_matches(['.', '!', '?']);
    let l = t.to_lowercase();
    let after = |prefixes: &[&str]| prefixes.iter().find_map(|p| l.strip_prefix(p).and_then(|_| t.get(p.len()..)).map(|r| r.trim().to_string())).filter(|s| !s.is_empty());
    if matches!(l.as_str(), "take me home" | "directions home" | "get directions home" | "navigate home" | "drive home" | "how do i get home" | "start directions home") {
        return Some(("intent.navigate", json!({ "to": "home" }), "Starting directions home.".into()));
    }
    if let Some(to) = after(&["navigate to ", "directions to ", "get directions to ", "take me to ", "drive to ", "how do i get to "]) {
        return Some(("intent.navigate", json!({ "to": to }), format!("Starting directions to {to}.")));
    }
    // "Install Telegram": Google Play opens on it. Installing stays the owner's tap.
    if let Some(app) = after(&["install ", "download ", "get the app ", "find the app "]) {
        let app = app.trim_start_matches("the ").trim_end_matches(" from the play store").trim_end_matches(" from google play").trim_end_matches(" from play store").trim_end_matches(" app").trim().to_string();
        if !app.is_empty() { return Some(("intent.store", json!({ "query": app, "package": pine_apps::market::package_for(&app) }), format!("Here's {app} in {}. Tap Install there and it will show up in your apps.", store_name()))) }
    }
    if let Some(q) = after(&["play "]) {
        let q = q.trim_end_matches(" on spotify").trim_end_matches(" on youtube music").trim_end_matches(" on youtube").trim().to_string();
        // Timers, alarms and the like stay with Joy.
        if !q.is_empty() && !["the timer", "my voicemail"].iter().any(|p| q.to_lowercase().starts_with(p)) {
            return Some(("intent.play", json!({ "query": q }), format!("Playing {q}.")));
        }
    }
    None
}

/// "Email Sam about the flower order": (who, what it's about). Joy starts the
/// email in the phone's mail app (Gmail) for the owner to check and send.
fn email_request(text: &str) -> Option<(String, String)> {
    let t = text.trim().trim_end_matches(['.', '!', '?']);
    let words: Vec<&str> = t.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.trim_matches(',').to_lowercase()).collect();
    let is = |i: usize, set: &[&str]| low.get(i).is_some_and(|w| set.contains(&w.as_str()));
    let mail = ["email", "e-mail", "mail"];
    // "Hey Joy, can you please ..." in front changes nothing.
    let mut at = 0;
    loop {
        let n = [&["hey", "joy"][..], &["ok", "joy"], &["joy"], &["please"], &["can", "you"], &["could", "you"], &["would", "you"], &["will", "you"],
                 &["i", "need", "you", "to"], &["i", "want", "you", "to"], &["i", "need", "to"], &["i", "want", "to"], &["i'd", "like", "to"],
                 &["i", "would", "like", "to"], &["go", "ahead", "and"], &["let's"], &["just"]].iter()
            .find(|f| f.iter().enumerate().all(|(k, w)| low.get(at + k).map(String::as_str) == Some(*w))).map(|f| f.len());
        match n { Some(n) => at += n, None => break }
    }
    let rest: String = if is(at, &["email", "e-mail"]) {
        // "email Sam about ...", "email to Sam ..."
        let from = if is(at + 1, &["to"]) { at + 2 } else { at + 1 };
        words.get(from..)?.join(" ")
    } else if is(at, &["send", "write", "draft", "start", "compose", "shoot", "fire"]) {
        let v = if is(at + 1, &["off", "over", "out"]) { at + 2 } else { at + 1 };
        let m = (v..low.len().min(v + 8)).find(|&i| mail.contains(&low[i].as_str()))?;
        let fill = ["a", "an", "the", "test", "quick", "short", "new", "brief", "another", "second", "first", "little", "nice", "follow-up", "followup"];
        if (v..m).all(|i| fill.contains(&low[i].as_str())) {
            // "send a quick email to Sam about ..."
            if !is(m + 1, &["to"]) { return None }
            words.get(m + 2..)?.join(" ")
        } else {
            // "send Sam an email about ..."
            let end = (v..m).find(|&i| fill.contains(&low[i].as_str()))?;
            if end == v || end - v > 3 || !(end..m).all(|i| fill.contains(&low[i].as_str())) { return None }
            format!("{} {}", words[v..end].join(" "), words[m + 1..].join(" "))
        }
    } else { return None };
    let rest = rest.trim();
    if rest.is_empty() { return None }
    let rl = rest.to_lowercase();
    let (who, about) = [" about ", " saying ", " to say ", " telling them ", " that ", " asking ", ": ", ", "].iter()
        .filter_map(|sep| rl.find(sep).map(|i| (i, sep.len())))
        .min()
        .map(|(i, n)| (rest[..i].trim(), rest[i + n..].trim()))
        .unwrap_or((rest, ""));
    let who = who.trim_start_matches("the ").trim_start_matches("my ").trim();
    if who.is_empty() || who.split_whitespace().count() > 4 { return None }
    Some((who.to_string(), about.to_string()))
}

/// The email address for a name, from Contacts (or the name itself when it is an address).
fn email_for(rt: &Runtime, who: &str) -> Option<String> {
    if who.contains('@') { return Some(who.to_string()) }
    let v = ok(rt.call("contacts", "lookup", json!({ "query": who }))).ok()?;
    v.as_array()?.iter().filter_map(|c| c["email"].as_str()).find(|e| e.contains('@')).map(String::from)
}

/// "open Spotify" names one of the phone's own apps: (name, package).
fn named_app(text: &str) -> Option<(String, String)> {
    let t = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let name = ["open ", "launch ", "start "].iter().find_map(|p| t.strip_prefix(p))?
        .trim_start_matches("the ").trim_end_matches(" app").trim().to_string();
    // PineOS's own apps and Joy Store apps keep their usual path through Joy.
    if name.is_empty() || pine_apps::is_app(&name) || pine_hal::host::installed().is_none() { return None }
    phone_apps().ok()?.into_iter().find(|(n, _)| n.to_lowercase() == name)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn ok(r: Response) -> Result<Value, String> {
    match r { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
}

impl MobileShell {
    /// A short answer: in Joy's chat when it is open, otherwise as a note on the screen.
    fn say(&mut self, said: String) {
        match self.chat.as_mut() { Some(chat) => chat.push(Line::Joy(said)), None => self.toast = Some(said) }
    }

    /// Keep ATOM's jobs up to date from any screen, and say when one finishes.
    /// The PC is asked in the background (at most every 12 seconds), so a slow
    /// or missing PC never holds up the screen. A finished job gets a Done card
    /// in Joy's chat once; while Joy is closed a short note says it is ready.
    /// Keep the weather line on the home screen current. The fetch runs off
    /// the main thread, at most once every five minutes.
    fn weather_tick(&mut self, rt: &Runtime) {
        let got = self.weather_news.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(f) = got { let _ = ok(rt.call("weather", "put", json!({ "forecast": f }))); }
        if self.weather_tried.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300)) { return }
        self.weather_tried = Some(std::time::Instant::now());
        let Some(place) = ok(rt.call("weather", "due", Value::Null)).ok()
            .and_then(|p| serde_json::from_value::<pine_apps::weather::Place>(p).ok()) else { return };
        let slot = self.weather_news.clone();
        std::thread::spawn(move || {
            if let Ok(f) = pine_apps::weather::fetch(&place) {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = serde_json::to_value(f).ok();
            }
        });
    }

    /// What Joy's routines did on their own since the last look, into her chat (kept for when
    /// she opens, with a note on screen while she's closed). A yes/no she needs comes as the
    /// question itself, with its buttons. Returns the news, for notifications.
    pub fn routine_news(&mut self, rt: &Runtime) -> Vec<Value> {
        let news = ok(rt.call("routines", "news", json!({}))).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
        for n in &news {
            let (name, text) = (n["name"].as_str().unwrap_or("Routine"), n["text"].as_str().unwrap_or(""));
            let line = if n["confirm"] == true { Line::Confirm(format!("{name}: {text}")) } else { Line::Joy(format!("{name}: {text}")) };
            match self.chat.as_mut() {
                Some(chat) => chat.push(line),
                None => {
                    self.chat_kept.get_or_insert_with(load_chat).push(line);
                    self.toast = Some(if n["confirm"] == true { format!("{name}: Joy needs your OK. Open Joy to answer.") } else { format!("{name}: {}", short(text, 120)) });
                }
            }
        }
        news
    }

    /// New texts and messages in the phone's notifications: each one, once, goes to
    /// "when Mom texts" routines (only messaging apps; the first look only notes what's there).
    fn heard_tick(&mut self, rt: &Runtime) {
        let fresh: Vec<(String, String)> = {
            let seen = self.heard_keys.get_or_insert_with(Default::default);
            let first = seen.is_empty();
            let mut out = Vec::new();
            for n in &self.phone_items {
                if !seen.insert(n.key.clone()) || first { continue }
                let app = format!("{} {} {}", n.app, n.package, n.category).to_lowercase();
                let chatty = ["message", "sms", "mms", "whatsapp", "telegram", "signal", "messenger", "chat", "msg"].iter().any(|w| app.contains(w));
                if chatty && !n.title.is_empty() { out.push((n.title.clone(), n.text.clone())) }
            }
            if first && seen.is_empty() { seen.insert(String::new()); }
            out
        };
        for (from, text) in fresh { let _ = rt.call("routines", "heard", json!({ "from": from, "text": text })); }
    }

    /// Joy's conversation, opening her if she is closed. What was said
    /// before she was closed (or before the phone restarted) comes back.
    fn chat_mut(&mut self) -> &mut Vec<Line> {
        if self.chat.is_none() {
            let mut chat = self.chat_kept.take().unwrap_or_else(load_chat);
            // A new phone (a beta tester's): the first time Joy opens, she says
            // what she can do here and how to connect her to JoyCreate.
            let flag = pine_core::runtime_dir().join("joy-welcomed");
            if chat.is_empty() && !flag.exists() && !joy::JoyConfig::load().connected() {
                chat.push(Line::Joy(welcome(on_ios())));
                let _ = std::fs::write(&flag, b"1");
            }
            self.chat = Some(chat);
        }
        self.chat.as_mut().unwrap()
    }

    /// Close Joy but keep the conversation. Questions she was still waiting
    /// on become plain lines, so an old "Yes, do it" can't be tapped later.
    fn chat_close(&mut self) {
        let Some(chat) = self.chat.take() else { return };
        let mut kept: Vec<Line> = chat.into_iter().filter_map(|l| match l {
            Line::Thinking => None,
            Line::Confirm(t) => Some(Line::Joy(t)),
            l => Some(l),
        }).collect();
        if kept.len() > 60 { kept.drain(..kept.len() - 60); }
        let _ = std::fs::write(chat_path(), serde_json::to_vec(&kept).unwrap_or_default());
        self.chat_kept = Some(kept);
    }

    /// Joy goes first (Android asks every 12 s, also with the screen off): the one thing for
    /// the lock screen, and the nudges that are due now, each once.
    pub fn first_look(&mut self, rt: &Runtime) -> Value {
        let st = ok(rt.call("first", "look", json!({}))).unwrap_or(Value::Null);
        let on = |k: &str| st["kinds"].as_array().into_iter().flatten().any(|x| x["kind"] == k && x["on"] == true);
        let mut one = Value::Null;
        if on("one") {
            let items = phone_notifications().map(|(_, i)| i).unwrap_or_default();
            let triage = self.triage.get_or_insert_with(load_triage).clone();
            let who: Vec<String> = items.iter().filter(|n| match triage.get(&n.key).map(String::as_str) { Some("mine") => true, None => needs_you(n, note_kind(n)), _ => false })
                .map(|n| if n.title.is_empty() { n.app.clone() } else { n.title.clone() }).collect();
            let ready = self.drafts.lock().unwrap().iter().filter(|(k, d)| d.state == "ready" && items.iter().any(|n| &n.key == *k && n.reply)).count();
            let names = match who.len() { 0 => String::new(), 1 => who[0].clone(), 2 => format!("{} and {}", who[0], who[1]), n => format!("{}, {} and {} more", who[0], who[1], n - 2) };
            let wrote = match ready { 0 => "", 1 => " A reply is written and ready to send.", _ => " Replies are written and ready to send." };
            one = match who.len() {
                0 => match &st["next"] {
                    Value::Null => Value::Null,
                    e => json!({ "title": format!("Next: {}", e["title"].as_str().unwrap_or("")), "body": format!("{} at {}{}", e["day"].as_str().unwrap_or(""), e["time"].as_str().unwrap_or(""),
                        e["place"].as_str().filter(|p| !p.is_empty()).map(|p| format!(", {p}")).unwrap_or_default()) }),
                },
                1 => json!({ "title": format!("{names} needs you"), "body": format!("Open Joy to answer.{wrote}") }),
                n => json!({ "title": format!("{n} things need you"), "body": format!("{names}.{wrote}") }),
            };
        }
        json!({ "one": one, "nudges": st["nudges"] })
    }

    /// The owner swiped one of Joy's nudges away. The second time in a row for a kind, she
    /// stops sending it and says so once, in her chat and back to the phone.
    pub fn first_wave(&mut self, rt: &Runtime, kind: &str) -> Value {
        let r = ok(rt.call("first", "wave", json!({ "kind": kind }))).unwrap_or(Value::Null);
        if let Some(said) = r["said"].as_str() {
            match self.chat.as_mut() { Some(chat) => chat.push(Line::Joy(said.into())), None => self.chat_kept.get_or_insert_with(load_chat).push(Line::Joy(said.into())) }
        }
        r
    }

    /// For the phone's own background check (Android, every 12 s even with the screen off or
    /// locked, when the page itself is paused): keeps ATOM's jobs up to date, and when `notify`
    /// (PineOS isn't on screen) returns each newly finished job once, for a notification.
    pub fn atom_alerts(&mut self, notify: bool) -> Value {
        self.atom_tick();
        let tasks = self.atom.get_or_insert_with(load_atom);
        // Jobs still running on the PC: while there are any, Android keeps PineOS awake with the
        // screen locked (JoyWaitService) so the Done alert still comes.
        let open = tasks.iter().filter(|t| !finished(&t.status)).count();
        if !notify { return json!({ "finished": [], "open": open }) }
        let mut out = Vec::new();
        for t in tasks.iter_mut().filter(|t| finished(&t.status) && !t.told && !t.pinged) {
            t.pinged = true;
            if let Line::Done { title, text, .. } = done_line(t) { out.push(json!({ "id": t.id, "title": title, "text": short(&text, 300) })) }
        }
        if !out.is_empty() { save_atom(tasks) }
        json!({ "finished": out, "open": open })
    }

    fn atom_tick(&mut self) {
        let tasks = self.atom.get_or_insert_with(load_atom);
        let news = self.atom_news.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(news) = news {
            let mut changed = false;
            for (id, v) in news {
                // ATOM's open questions for this phone's jobs, each on its job.
                if id == "@approvals" {
                    for t in tasks.iter_mut() {
                        let ask = v.as_array().into_iter().flatten().find(|a| a["run"].as_str() == Some(t.id.as_str()))
                            .and_then(|a| Some((a["id"].as_u64()?, [a["request"].as_str().unwrap_or(""), a["detail"].as_str().unwrap_or("")].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(": "))));
                        if ask.is_some() && t.ask.as_ref().map(|a| a.0) != ask.as_ref().map(|a| a.0) { self.toast = Some("ATOM needs your OK. It's on your rundown.".into()) }
                        t.ask = ask;
                    }
                    continue;
                }
                let Some(t) = tasks.iter_mut().find(|t| t.id == id && !finished(&t.status)) else { continue };
                let status = v["status"].as_str().unwrap_or("running").to_string();
                let summary = v["summary"].as_str().unwrap_or("").to_string();
                let waiting = v["waiting_on"].as_str().map(String::from);
                let made: Vec<MadeItem> = serde_json::from_value(v["made"].clone()).unwrap_or_default();
                let saved: Vec<(String, String)> = serde_json::from_value(v["saved"].clone()).unwrap_or_default();
                if status != t.status || summary != t.summary || waiting != t.waiting_on || made != t.made || !saved.is_empty() { changed = true }
                t.status = status; t.summary = summary; t.waiting_on = waiting; t.made = made;
                if !saved.is_empty() { t.saved = saved }
            }
            if changed { save_atom(tasks) }
        }
        // Say what finished. When Joy opens she shows the Done card of every finished job not yet
        // cleared with Got it (once each, the chat is kept), then each new one as it finishes.
        let opened = self.chat.is_some() && !self.atom_chat_open;
        self.atom_chat_open = self.chat.is_some();
        let fresh: Vec<usize> = tasks.iter().enumerate().filter(|(_, t)| finished(&t.status) && (opened || !t.told)).map(|(i, _)| i).collect();
        if !fresh.is_empty() {
            if let Some(chat) = self.chat.as_mut() {
                for &i in fresh.iter().rev() { let l = done_line(&tasks[i]); if !chat.contains(&l) { chat.push(l) } tasks[i].told = true; }
                save_atom(tasks);
            }
        }
        // Ask the PC how the unfinished ones are going.
        let open: Vec<String> = tasks.iter().filter(|t| !finished(&t.status)).map(|t| t.id.clone()).collect();
        if open.is_empty() || self.atom_checked.is_some_and(|at| at.elapsed().as_secs() < 12) { return }
        if self.atom_busy.swap(true, std::sync::atomic::Ordering::SeqCst) { return }
        self.atom_checked = Some(std::time::Instant::now());
        let (slot, busy) = (self.atom_news.clone(), self.atom_busy.clone());
        std::thread::spawn(move || {
            let mut got = Vec::new();
            for id in open {
                let v = match id.strip_prefix("share:") { Some(s) => joy::share_status(s), None => joy::atom_status(&id) };
                let Some(mut v) = v else { break };
                // Done: what it made comes to the phone by itself, into Files.
                if v["status"] == "done" {
                    let made: Vec<MadeItem> = serde_json::from_value(v["made"].clone()).unwrap_or_default();
                    let (saved, _) = save_made(joy::gateway_base().as_deref(), &made);
                    if !saved.is_empty() { v["saved"] = json!(saved) }
                }
                got.push((id, v));
            }
            // When a job is waiting on the owner, see whether this phone may answer for them.
            if got.iter().any(|(_, v)| v["status"] == "waiting") {
                got.push(("@approvals".to_string(), joy::atom_approvals().map(|v| v["approvals"].clone()).unwrap_or(Value::Null)));
            }
            if !got.is_empty() { *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(got) }
            busy.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }

    /// The rundown: the first home screen. What needs the owner today, each with a way to act on it.
    /// Notification text stays on the phone; a Joy button only puts a request in Joy's box, unsent.
    fn rundown(&mut self, rt: &Runtime) -> String {
        let t = ok(rt.call("apps", "today", Value::Null)).unwrap_or(Value::Null);
        let joy = |label: &str, draft: String| format!("<button class=\"pm-joy\" data-draft=\"{}\">{}</button>", esc(&draft), esc(label));
        let events: Vec<&str> = t["events"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let pilot = ok(rt.call("autopilot", "status", json!({}))).unwrap_or(Value::Null);
        // What autopilot left for the owner with a reply worth approving: Joy drafts it below.
        for key in ok(rt.call("autopilot", "hand", json!({}))).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(Value::as_str) {
            let t = self.triage.get_or_insert_with(load_triage);
            if self.phone_items.iter().any(|n| n.key == key) && !t.contains_key(key) { t.insert(key.into(), "joy".into()); save_triage(t); }
        }
        let items = &self.phone_items;
        let kind = note_kind;
        // Jobs ATOM is doing on the PC (kept up to date by atom_tick).
        let tasks = self.atom.get_or_insert_with(load_atom).clone();
        // Who handles what: the owner sorts each notification once; ones that left the phone are forgotten.
        let triage = self.triage.get_or_insert_with(load_triage);
        if self.phone_notes == Some(true) && triage.keys().any(|k| !items.iter().any(|n| &n.key == k)) {
            triage.retain(|k, _| items.iter().any(|n| &n.key == k));
            save_triage(triage);
        }
        let triage = triage.clone();
        let of = |n: &PhoneNote| triage.get(&n.key).map(String::as_str).unwrap_or("");
        let (mine, skip) = (items.iter().filter(|n| of(n) == "mine").count(), items.iter().filter(|n| of(n) == "skip").count());
        // Joy sorts what the owner hasn't: what needs them goes on top, the rest waits in one line.
        let needs = |n: &PhoneNote| of(n) == "" && needs_you(n, kind(n));
        let rest = |n: &PhoneNote| of(n) == "" && !needs_you(n, kind(n));
        let (need, wait) = (items.iter().filter(|n| needs(n)).count(), items.iter().filter(|n| rest(n)).count());
        let first = ok(rt.call("first", "status", json!({}))).unwrap_or(Value::Null);
        let ahead = first["ahead"].as_bool();
        let with_joy = items.iter().filter(|n| of(n) == "joy").count();
        // Joy starts on anything handed to it that it hasn't written for yet. Only that one item goes to the owner's PC.
        // With "replies ready and waiting" on, she also starts on the newest few that need an answer.
        let early: Vec<&PhoneNote> = if ahead == Some(true) { items.iter().filter(|n| needs(n) && n.reply).take(3).collect() } else { vec![] };
        for n in items.iter().filter(|n| of(n) == "joy").chain(early.iter().copied()) {
            let mut d = self.drafts.lock().unwrap();
            if d.contains_key(&n.key) { continue }
            d.insert(n.key.clone(), Draft { state: "working", text: String::new() });
            let (drafts, n) = (self.drafts.clone(), n.clone());
            std::thread::spawn(move || {
                let who = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                let system = if n.reply {
                    "You are Joy, the assistant on the owner's phone. Write the reply the owner would send to the message below: short, warm, plain words, first person, as the owner. If the message asks something only the owner can know or decide, write a brief holding reply that says they will get back soon. Give only the reply text, with no quotation marks and no explanation."
                } else {
                    "You are Joy, the assistant on the owner's phone. In one or two short sentences, tell the owner what the notification below is about and what, if anything, they should do about it. Plain words, no preamble."
                };
                let user = format!("From {who} in {}: {}", n.app, n.text.chars().take(600).collect::<String>());
                let done = match joy::write(system, &user) {
                    Ok(t) => Draft { state: "ready", text: t.trim().trim_matches('"').chars().take(600).collect() },
                    Err(e) => Draft { state: "failed", text: e },
                };
                drafts.lock().unwrap().insert(n.key, done);
            });
        }
        self.drafts.lock().unwrap().retain(|k, _| items.iter().any(|n| &n.key == k));
        let drafts = self.drafts.lock().unwrap().clone();
        let waiting = tasks.iter().filter(|t| t.status == "waiting").count();
        let count = need + wait + mine + with_joy + events.len() + waiting;
        let sum = if items.is_empty() {
            match count { 0 => "You're all caught up.".to_string(), 1 => "1 thing to catch up on.".to_string(), n => format!("{n} things to catch up on.") }
        } else {
            let mut parts = vec![];
            if need > 0 { parts.push(format!("{need} {} you", if need == 1 { "needs" } else { "need" })) }
            if wait > 0 { parts.push(format!("{wait} can wait")) }
            if mine > 0 { parts.push(format!("{mine} for you")) }
            if with_joy > 0 { parts.push(format!("{with_joy} with Joy")) }
            if skip > 0 { parts.push(format!("{skip} not important")) }
            if !events.is_empty() { parts.push(format!("{} on your calendar", events.len())) }
            format!("{}.", parts.join(", "))
        };
        let mut h = format!("<div id=\"pm-today\" hidden><h2>Good {}.</h2><p class=\"pm-tsum\">{}</p>", esc(t["part"].as_str().unwrap_or("day")), esc(&sum));
        h.push_str(&autopilot_card(&pilot));
        // How many from each app, busiest first.
        let mut per: Vec<(String, usize)> = vec![];
        for n in items.iter().filter(|n| of(n) != "skip") {
            match per.iter_mut().find(|(a, _)| *a == n.app) { Some(p) => p.1 += 1, None => per.push((n.app.clone(), 1)) }
        }
        per.sort_by(|a, b| b.1.cmp(&a.1));
        if !events.is_empty() { per.push(("Calendar".into(), events.len())) }
        if !per.is_empty() {
            h.push_str("<div class=\"pm-counts\">");
            for (app, n) in &per { h.push_str(&format!("<span class=\"pm-chip\"><b>{n}</b> {}</span>", esc(app))) }
            h.push_str("</div>");
        }
        if let Some(w) = t["weather"].as_str() { h.push_str(&format!("<div class=\"pm-tcard p-glass\"><small>Weather</small><span>{}</span></div>", esc(w))) }
        if !tasks.is_empty() {
            h.push_str("<h4>ATOM on your PC</h4>");
            for t in &tasks {
                let (label, note) = match t.status.as_str() {
                    "waiting" => ("Needs your OK", format!("Waiting for you to Allow in JoyCreate on your PC: {}", t.waiting_on.as_deref().unwrap_or("its next step"))),
                    "done" => ("Done", t.summary.clone()),
                    "failed" => ("Didn't finish", t.summary.clone()),
                    "unknown" => ("Not found", "JoyCreate no longer has this job.".to_string()),
                    _ => ("Working", t.summary.clone()),
                };
                // A step this phone may answer: say what ATOM wants to do, and take the owner's answer here.
                let (note, answer) = match (&t.ask, t.status.as_str()) {
                    (Some((ask, what)), "waiting") => (format!("ATOM wants to {}", plain_step(what).chars().take(400).collect::<String>()),
                        send_btn("Allow", json!({ "type": "atom_answer", "ask": ask, "allow": true }), None, true) + &send_btn("Don't allow", json!({ "type": "atom_answer", "ask": ask, "allow": false }), None, false)),
                    _ => (note, String::new()),
                };
                h.push_str(&format!("<div class=\"pm-tcard p-glass pm-atom {}\"><small>{}</small><b>{}</b><span>{}</span><div class=\"pm-tacts\">{answer}<button class=\"pm-send\" data-send=\"{}\">{}</button></div></div>",
                    esc(&t.status), label, esc(&t.request), esc(&note), esc(&json!({ "type": "atom_done", "id": t.id }).to_string()),
                    if matches!(t.status.as_str(), "done" | "failed" | "unknown") { "Clear" } else { "Hide" }));
            }
        }
        // Asked while the PC was out of reach.
        let saved = ok(rt.call("later", "list", Value::Null)).unwrap_or(Value::Null);
        if let Some(jobs) = saved["jobs"].as_array().filter(|j| !j.is_empty()) {
            h.push_str("<h4>Saved for when your PC is back</h4>");
            for j in jobs {
                h.push_str(&format!("<div class=\"pm-tcard p-glass\"><b>{}</b><div class=\"pm-tacts\">{}</div></div>",
                    esc(&j["text"].as_str().unwrap_or("").chars().take(160).collect::<String>()), send_btn("Don't do it", json!({ "type": "later_drop", "id": j["id"] }), None, false)));
            }
        }
        if !events.is_empty() {
            h.push_str("<h4>Today</h4>");
            for e in &events {
                h.push_str(&format!("<div class=\"pm-tcard p-glass\"><small>Calendar</small><b>{}</b><div class=\"pm-tacts\">{}</div></div>", esc(e),
                    joy("Reschedule", format!("Ask ATOM to reschedule \"{e}\" to "))));
            }
        }
        match self.phone_notes {
            Some(false) => h.push_str("<div class=\"pm-tcard p-glass\"><b>Calls, texts and email</b><span>Turn on phone notifications and they show up here, with Joy ready to help you answer.</span><div class=\"pm-tacts\"><button class=\"pm-notif-btn primary\">Turn on</button></div></div>"),
            Some(true) => {
                let label = |k: &str| match k { "call" => "Call", "text" => "Message", "email" => "Email", "event" => "Reminder", _ => "" };
                let card = |n: &PhoneNote, acts: String| {
                    let who = if n.title.is_empty() { n.app.as_str() } else { n.title.as_str() };
                    let l = label(kind(n));
                    format!("<div class=\"pm-tcard p-glass\" data-note=\"{}\"><small>{}{}</small><b>{}</b><span>{}</span><div class=\"pm-tacts\">{acts}</div></div>",
                        esc(&n.key), esc(&n.app), if l.is_empty() || n.app.eq_ignore_ascii_case(l) { String::new() } else { format!(" · {l}") }, esc(who), esc(&n.text.chars().take(160).collect::<String>()))
                };
                let sort = |n: &PhoneNote, label: &str, to: &str, primary: bool| send_btn(label, json!({ "type": "sort", "key": n.key, "to": to }), None, primary);
                let open = |n: &PhoneNote| if n.package.is_empty() { String::new() } else { format!("<button class=\"pm-topen\" data-note=\"{}\">Open</button>", esc(&n.key)) };
                if with_joy > 0 {
                    h.push_str("<h4>Joy is handling</h4>");
                    for n in items.iter().filter(|n| of(n) == "joy") {
                        let who = if n.title.is_empty() { n.app.as_str() } else { n.title.as_str() };
                        let d = drafts.get(&n.key).cloned().unwrap_or(Draft { state: "working", text: String::new() });
                        let back = sort(n, "I'll handle it", "mine", false);
                        let acts = match (d.state, n.reply) {
                            ("ready", true) => format!("<label class=\"pm-dlabel\">Joy's reply to {}. Change it if you like.<textarea class=\"pm-dtext\" id=\"{id}\" rows=\"3\">{}</textarea></label>\
                                <button class=\"pm-send primary\" data-from=\"{id}\" data-send=\"{}\">Approve and send</button>{back}{}",
                                esc(who), esc(&d.text), esc(&json!({ "type": "draft_send", "key": n.key }).to_string()), open(n), id = box_id(&n.key)),
                            ("ready", false) => format!("<p class=\"pm-dnote\">{}</p>{}<button class=\"pm-tdone\" data-key=\"{}\">Done</button>{back}", esc(&d.text), open(n), esc(&n.key)),
                            ("sent", _) => format!("<p class=\"pm-dnote\">Sent: {}</p><button class=\"pm-tdone\" data-key=\"{}\">Done</button>", esc(&d.text), esc(&n.key)),
                            ("failed", _) => format!("<p class=\"pm-dnote\">Joy couldn't do this one. {}</p>{}{back}", esc(&d.text), send_btn("Try again", json!({ "type": "draft_again", "key": n.key }), None, false)),
                            _ => format!("<p class=\"pm-dnote pm-dwork\">{}</p>{back}", if n.reply { "Joy is writing a reply for you to approve…" } else { "Joy is reading this…" }),
                        };
                        h.push_str(&card(n, acts));
                    }
                }
                if need > 0 {
                    h.push_str("<h4>Needs you</h4>");
                    // Asked once: a reply waiting means each of these messages goes to the owner's AI.
                    if ahead.is_none() && items.iter().any(|n| needs(n) && n.reply) {
                        h.push_str(&format!("<div class=\"pm-tcard p-glass pm-ahead\"><b>Want replies ready and waiting?</b><span>Joy can write a reply to each message that needs one, so you only tap Send. Each of those messages goes to the AI on your PC.</span><div class=\"pm-tacts\">{}{}</div></div>",
                            send_btn("Yes, write them", json!({ "type": "ahead", "on": true }), None, true), send_btn("Not now", json!({ "type": "ahead", "on": false }), None, false)));
                    }
                    for n in items.iter().filter(|n| needs(n)).take(12) {
                        let sorts = sort(n, "I'll handle it", "mine", false) + &sort(n, "Not important", "skip", false) + &open(n);
                        let who = if n.title.is_empty() { n.app.as_str() } else { n.title.as_str() };
                        let acts = match drafts.get(&n.key).filter(|_| ahead == Some(true) && n.reply) {
                            Some(d) if d.state == "ready" => format!("<label class=\"pm-dlabel\">Joy's reply to {}. Change it if you like.<textarea class=\"pm-dtext\" id=\"{id}\" rows=\"3\">{}</textarea></label>\
                                <button class=\"pm-send primary\" data-from=\"{id}\" data-send=\"{}\">Send</button>{sorts}",
                                esc(who), esc(&d.text), esc(&json!({ "type": "draft_send", "key": n.key }).to_string()), id = box_id(&n.key)),
                            Some(d) if d.state == "sent" => format!("<p class=\"pm-dnote\">Sent: {}</p><button class=\"pm-tdone\" data-key=\"{}\">Done</button>", esc(&d.text), esc(&n.key)),
                            Some(d) if d.state == "working" => format!("<p class=\"pm-dnote pm-dwork\">Joy is writing a reply for you…</p>{sorts}"),
                            _ => sort(n, "I'll handle it", "mine", true) + &sort(n, "Joy handles it", "joy", false) + &sort(n, "Not important", "skip", false) + &open(n),
                        };
                        h.push_str(&card(n, acts));
                    }
                    if need > 12 { h.push_str(&format!("<p class=\"pm-tsum\">and {} more after these.</p>", need - 12)) }
                }
                if wait > 0 {
                    // One line for everything that can wait: how many, and from where.
                    let mut from: Vec<(String, usize)> = vec![];
                    for n in items.iter().filter(|n| rest(n)) {
                        match from.iter_mut().find(|(a, _)| *a == n.app) { Some(p) => p.1 += 1, None => from.push((n.app.clone(), 1)) }
                    }
                    from.sort_by(|a, b| b.1.cmp(&a.1));
                    let said: Vec<String> = from.iter().take(4).map(|(a, c)| format!("{c} from {a}")).collect();
                    h.push_str(&format!("<div class=\"pm-tcard p-glass pm-rest\"><span><b>{wait} can wait</b>: {}{}.</span><div class=\"pm-tacts\">{}{}</div></div>",
                        esc(&said.join(", ")), if from.len() > 4 { " and more" } else { "" },
                        send_btn(if self.rest_open { "Hide them" } else { "Show them" }, json!({ "type": "rest_show" }), None, false),
                        send_btn("None of these matter", json!({ "type": "rest_skip" }), None, false)));
                    if self.rest_open {
                        for n in items.iter().filter(|n| rest(n)).take(12) {
                            h.push_str(&card(n, sort(n, "I'll handle it", "mine", true) + &sort(n, "Joy handles it", "joy", false) + &sort(n, "Not important", "skip", false) + &open(n)));
                        }
                    }
                }
                if mine > 0 {
                    h.push_str("<h4>For you</h4>");
                    for n in items.iter().filter(|n| of(n) == "mine") {
                        let who = if n.title.is_empty() { n.app.as_str() } else { n.title.as_str() };
                        let said: String = n.text.chars().take(300).collect();
                        let acts = match kind(n) {
                            "call" => joy("Call back", format!("Call {who}")) + &joy("Text instead", format!("Text {who} saying ")),
                            "text" => joy("Reply with Joy", format!("Help me reply to {who}, who wrote: \"{said}\". Say ")),
                            "email" => joy("Reply with Joy", format!("Help me answer this email, \"{who}\": \"{said}\". Say ")) + &joy("Hand to ATOM", format!("Ask ATOM to draft a reply to the email \"{who}\" saying ")),
                            "event" => joy("Reschedule", format!("Ask ATOM to reschedule \"{who}\" to ")),
                            _ => String::new(),
                        };
                        h.push_str(&card(n, format!("{acts}{}<button class=\"pm-tdone\" data-key=\"{}\">Done</button>{}", open(n), esc(&n.key), sort(n, "Not important", "skip", false))));
                    }
                }
                if skip > 0 {
                    h.push_str(&format!("<h4>Not important ({skip})</h4><div class=\"pm-tcard p-glass pm-skip\">"));
                    for n in items.iter().filter(|n| of(n) == "skip").take(8) {
                        let who = if n.title.is_empty() { n.text.as_str() } else { n.title.as_str() };
                        h.push_str(&format!("<div class=\"pm-srow\" data-note=\"{}\"><span>{}: {}</span>{}</div>", esc(&n.key), esc(&n.app), esc(&who.chars().take(60).collect::<String>()), sort(n, "Put back", "", false)));
                    }
                    h.push_str(&format!("<div class=\"pm-tacts\">{}</div></div>", send_btn("Clear them from my phone", json!({ "type": "skip_clear" }), None, false)));
                }
            }
            None => {}
        }
        if let Some(n) = t["tomorrow"].as_u64().filter(|n| *n > 0) { h.push_str(&format!("<p class=\"pm-tsum\">Tomorrow: {n} on your calendar.</p>")) }
        h.push_str("</div>");
        h
    }

    /// The press-and-hold menu for a home screen tile or group.
    /// A tile's name for messages.
    fn key_name(&self, key: &str) -> String {
        if let Some(id) = key.strip_prefix("app:") { return pine_shell::app_label(id).to_string() }
        if let Some(id) = key.strip_prefix("web:") { if let Some(t) = self.store_tiles.iter().find(|t| t.id == id) { return t.name.clone() } }
        "That app".into()
    }

    /// Something for Joy Space to show once (see `cue`).
    fn cue(&mut self, mut v: Value) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        v["seq"] = json!(now);
        self.cue = Some(v);
    }

    /// Everything that can be on the home screen, by name: (name, key).
    /// `phone` adds the phone's own apps that aren't there yet.
    fn app_names(&mut self, phone: bool) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = pine_shell::home_apps().iter().chain(pine_shell::SUITE).map(|(id, label, _)| (label.to_string(), format!("app:{id}"))).collect();
        out.extend(self.store_tiles.iter().map(|t| (t.name.clone(), format!("web:{}", t.id))));
        out.extend(self.pins.get_or_insert_with(load_pins).iter().map(|(n, p)| (n.clone(), format!("pkg:{p}"))));
        out.extend(self.home.get_or_insert_with(crate::home::Home::load).groups().into_iter().map(|g| (g.clone(), format!("group:{g}"))));
        if phone {
            for (n, p) in phone_apps().unwrap_or_default() {
                let key = format!("pkg:{p}");
                if !out.iter().any(|(_, k)| *k == key) { out.push((n, key)) }
            }
        }
        out
    }

    /// The app the owner means by `said` ("the calculator", "whatsapp").
    fn find_app(&mut self, said: &str) -> Option<(String, String)> {
        let w = said.trim().to_lowercase();
        let w = w.trim_start_matches("the ").trim_end_matches(" app").trim();
        if w.is_empty() { return None }
        let pick = |all: &[(String, String)]| -> Option<(String, String)> {
            let l = |n: &str| n.to_lowercase();
            all.iter().find(|(n, _)| l(n) == w)
                .or_else(|| all.iter().find(|(n, _)| l(n).starts_with(w)))
                .or_else(|| all.iter().find(|(n, _)| l(n).split_whitespace().any(|p| p == w)))
                .or_else(|| all.iter().find(|(n, _)| w.len() >= 4 && l(n).contains(w)))
                .cloned()
        };
        let mine = self.app_names(false);
        pick(&mine).or_else(|| pick(&self.app_names(true)))
    }

    /// Put an app on screen `page`: a phone app is kept on the home screen, a hidden one comes back.
    fn put_on(&mut self, key: &str, name: &str, page: usize) {
        if let Some(pkg) = key.strip_prefix("pkg:") {
            let mut pins = self.pins.take().unwrap_or_else(load_pins);
            if !pins.iter().any(|(_, p)| p == pkg) {
                pins.push((name.to_string(), pkg.to_string()));
                let _ = std::fs::write(pins_path(), serde_json::to_vec(&pins).unwrap_or_default());
            }
            self.pins = Some(pins);
        }
        let home = self.home.get_or_insert_with(crate::home::Home::load);
        if key.starts_with("app:") || key.starts_with("web:") { home.add(key, page, extra_tile(key)) } else { home.move_to(key, page) }
        home.save();
    }

    /// Do what the owner said to Joy Space. None: not something for the space after all (Joy answers as usual).
    fn space_talk(&mut self, rt: &Runtime, cmd: crate::spacetalk::Cmd, here: Option<usize>) -> Option<String> {
        use crate::spacetalk::{Cmd, Dest};
        let here = here.unwrap_or(0);
        let world = |t: &str| match t { "ocean" => "an ocean", "forest" => "a forest", "sunset" => "a sunset", "neon" => "a neon city", "candy" => "a candy land", _ => "a galaxy" };
        let home = |s: &mut Self| s.home.get_or_insert_with(crate::home::Home::load).clone();
        Some(match cmd {
            Cmd::Go(name) => match home(self).find_screen(&name) {
                Some(n) => { self.cue(json!({ "go": n })); format!("Here's your {} screen.", home(self).name(n)) }
                None => format!("You don't have a screen called {name} yet. Say \"make me a {} screen\" and I'll build it.", name.to_lowercase()),
            },
            Cmd::Find(app) => {
                // Not an app here: Joy answers as usual ("find a pharmacy" is a question for Joy).
                let (name, key) = self.find_app(&app)?;
                let h = home(self);
                if !h.shows(&key, extra_tile(&key)) { return Some(format!("{name} isn't on your home screen. It's in All apps, and you can hold it there to add it.")) }
                let at = h.place(&key).page;
                self.cue(json!({ "go": at, "face": key, "find": key }));
                match h.place(&key).group { Some(g) => format!("{name} is in your {g} group."), None => format!("Here's {name}, on your {} screen.", h.name(at)) }
            }
            Cmd::Move { app, to } => {
                let (name, key) = self.find_app(&app)?;
                let h = home(self);
                let (page, near) = match to {
                    Dest::Here => (here.min(h.screens() - 1), None),
                    Dest::New => (h.screens(), None),
                    Dest::Screen(s) => match h.find_screen(&s) {
                        Some(n) => (n, None),
                        // A screen that isn't there yet is made for it.
                        None => { let n = self.home.as_mut().unwrap().make_screen(&s, crate::spacetalk::theme_for(&s)); (n, None) }
                    },
                    Dest::Near(other) => match self.find_app(&other) {
                        Some((oname, k)) if k != key => (h.place(&k).page, Some((k, oname))),
                        _ => return Some(format!("I couldn't find {other} on your home screen.")),
                    },
                };
                self.put_on(&key, &name, page);
                let h = home(self);
                let at = h.place(&key).page;
                let mut cue = json!({ "go": at, "face": key });
                if let Some((k, _)) = &near { cue["near"] = json!([key, k]); }
                self.cue(cue);
                match near { Some((_, oname)) => format!("{name} is next to {oname} now."), None => format!("{name} is on your {} screen.", h.name(at)) }
            }
            Cmd::Make { name, theme, apps } => {
                let n = self.home.get_or_insert_with(crate::home::Home::load).make_screen(&name, &theme);
                let mut keys: Vec<(String, String)> = Vec::new();
                if apps.is_empty() {
                    let (builtin, words) = crate::spacetalk::category(&name);
                    for id in builtin { keys.push((pine_shell::app_label(id).to_string(), format!("app:{id}"))) }
                    if !words.is_empty() {
                        for (n2, k) in self.app_names(true) {
                            let l = n2.to_lowercase();
                            if !k.starts_with("app:") && words.iter().any(|w| l.contains(w)) && !keys.iter().any(|(_, kk)| *kk == k) { keys.push((n2, k)) }
                        }
                    }
                    // Nothing obvious: Joy picks from what's on the phone, when she can reach the PC.
                    let online = ok(rt.call("system", "info", Value::Null)).map(|i| !i["ai"].as_str().unwrap_or("local").starts_with("local")).unwrap_or(false);
                    if keys.is_empty() && online {
                        let all = self.app_names(true);
                        let list: Vec<&str> = all.iter().map(|(n2, _)| n2.as_str()).collect();
                        if let Ok(pick) = joy::write("You arrange a phone's home screen. Answer with only app names from the list, separated by commas, at most 8. No other words.",
                            &format!("Which of these apps belong on a screen called \"{name}\"? Apps: {}", list.join(", "))) {
                            for p in pick.split(',') { if let Some(found) = self.find_app(p) { if !keys.contains(&found) { keys.push(found) } } }
                        }
                    }
                } else {
                    for a in &apps { if let Some(found) = self.find_app(a) { if !keys.contains(&found) { keys.push(found) } } }
                }
                keys.truncate(10);
                for (n2, k) in &keys { self.put_on(k, n2, n) }
                let h = home(self);
                self.cue(json!({ "go": n }));
                let names: Vec<&str> = keys.iter().map(|(n2, _)| n2.as_str()).collect();
                match names.len() {
                    0 => format!("I made your {} screen, {} world. It's empty for now: say \"move Maps to {}\", or hold an app and drag it onto its door.", h.name(n), world(h.theme(n)), h.name(n)),
                    _ => format!("Here's your {} screen, {} world, with {}.", h.name(n), world(h.theme(n)), and_list(&names)),
                }
            }
            Cmd::Theme { screen, theme } => {
                let h = home(self);
                let n = match screen { None => here.min(h.screens() - 1), Some(s) => h.find_screen(&s)? };
                let hm = self.home.as_mut().unwrap();
                hm.theme_screen(n, &theme);
                hm.save();
                let said = format!("Your {} screen is {} world now.", hm.name(n), world(&theme));
                self.cue(json!({ "go": n }));
                said
            }
            Cmd::Rename { screen, name } => {
                let h = home(self);
                let n = match screen { None => here.min(h.screens() - 1), Some(s) => h.find_screen(&s)? };
                let old = h.name(n);
                let hm = self.home.as_mut().unwrap();
                hm.name_screen(n, &name);
                hm.save();
                let said = format!("{old} is called {} now.", hm.name(n));
                self.cue(json!({ "go": n }));
                said
            }
            Cmd::Wear { slot, item } => {
                let hm = self.home.get_or_insert_with(crate::home::Home::load);
                if !hm.wear(&slot, &item) { return None }
                hm.save();
                self.cue(json!({ "hello": true }));
                let thing = match (slot.as_str(), item.as_str()) {
                    (_, "") => return Some(format!("Okay, the {slot} is off.")),
                    ("hat", "santa") => "my Santa hat", ("hat", "party") => "a party hat", ("hat", "top") => "a top hat", ("hat", "crown") => "a crown",
                    ("hat", "cap") => "a cap", ("hat", "flower") => "a flower", ("hat", "wizard") => "a wizard hat",
                    ("glasses", "shades") => "star shades", ("glasses", "heart") => "heart glasses", ("glasses", _) => "glasses",
                    ("cape", "gold") => "a gold cape", ("cape", "violet") => "a violet cape", _ => "a red cape",
                };
                format!("Ta-da! I'm wearing {thing}.")
            }
            Cmd::Tidy => {
                let hm = self.home.get_or_insert_with(crate::home::Home::load);
                let n = here.min(hm.screens() - 1);
                hm.tidy_screen(n);
                hm.save();
                self.cue(json!({ "go": n, "tidy": true }));
                "All tidy!".into()
            }
            Cmd::Focus(min) => {
                self.cue(json!({ "focus": min }));
                if min == 0 { "Focus is over. Nice work!".into() } else { format!("Focus time: {min} minutes. I'll hold your news until you're done.") }
            }
            Cmd::Postcard => { self.cue(json!({ "postcard": true })); "Let's make a postcard!".into() }
            Cmd::Garden { plant } => {
                if plant { self.cue(json!({ "go": 0, "pick": true })); "Pick photos to plant in your Memory Garden.".into() }
                else {
                    let n = self.home.get_or_insert_with(crate::home::Home::load).garden.len();
                    self.cue(json!({ "go": 0, "garden": true }));
                    if n == 0 { "Your Memory Garden is empty. Say \"plant a photo\" to start it.".into() } else { format!("Here's your Memory Garden: {n} photo{}.", if n == 1 { "" } else { "s" }) }
                }
            }
            Cmd::Invite => { self.cue(json!({ "invite": true })); "Let's invite a friend over!".into() }
            Cmd::Morning => {
                self.cue(json!({ "morning": true }));
                "Good morning! Here's your day.".into()
            }
            Cmd::Dance => {
                self.cue(json!({ "dance": true }));
                "Watch my moves!".into()
            }
            Cmd::Play(what) => {
                self.page = None;
                self.cue(json!({ "play": what }));
                "Yay, let's play!".into()
            }
            Cmd::Fireworks(words) => {
                self.page = None;
                self.cue(json!({ "fireworks": true, "words": words }));
                if words.is_empty() { "Ooh! Look up!".into() } else { "Happy New Year! 🎉".into() }
            }
            Cmd::Weather(kind) => {
                self.cue(json!({ "weather": kind }));
                match kind.as_str() {
                    "snow" => "Let it snow!", "rain" => "Here comes the rain.", "storm" => "Ooh, thunder!", "fog" => "Spooky fog...",
                    "clear" => "Sunshine for you!", _ => "Clouds rolling in.",
                }.into()
            }
            Cmd::Avatar(what) => {
                let w = what.to_lowercase();
                let id = crate::home::AVATARS.iter().find(|(id, label)| w == *id || label.to_lowercase().split_whitespace().any(|p| p == w)).map(|a| a.0).or_else(|| Some(match w.as_str() {
                    "cat" | "kitty" | "kitten" => "pip", "fox" => "kit", "robot" | "bot" | "atom" => "atom", "astronaut" | "spaceman" | "space man" => "astro",
                    "slime" | "blob" | "goo" => "bloop", "star" | "fairy" | "sprite" | "orb" | "spirit" => "nova", _ => return None }));
                let Some(id) = id else {
                    let names: Vec<&str> = crate::home::AVATARS.iter().map(|a| a.1).collect();
                    return Some(format!("I can be {}. Which one?", or_list(&names)));
                };
                let hm = self.home.get_or_insert_with(crate::home::Home::load);
                hm.avatar = if id == "atom" { String::new() } else { id.to_string() };
                hm.save();
                self.cue(json!({ "hello": true }));
                let label = crate::home::AVATARS.iter().find(|a| a.0 == id).map(|a| a.1).unwrap_or("ATOM");
                format!("Hi, I'm {label}! Hold me any time to change me.")
            }
        })
    }

    /// Press and hold on a built-in or Joy Store app in All apps.
    fn key_sheet(&mut self, key: &str, name: &str) -> String {
        let home = self.home.get_or_insert_with(crate::home::Home::load);
        let on = home.shows(key, extra_tile(key));
        let open = match key.split_once(':') {
            Some(("app", id)) => send_btn("Open", json!({ "type": "open", "app": id }), None, true),
            Some(("web", id)) => format!("<button class=\"primary\" data-call=\"store.launch\" data-args=\"{}\">Open</button>", esc(&json!({ "id": id }).to_string())),
            _ => String::new(),
        };
        let toggle = if on { send_btn("Remove from home screen", json!({ "type": "home_remove", "key": key }), None, false) }
            else { format!("<button class=\"pm-send pm-addhome\" data-send=\"{}\">Add to home screen</button>", esc(&json!({ "type": "home_add", "key": key }).to_string())) };
        format!("<div class=\"pm-menu\"><button class=\"pm-mscrim\" aria-label=\"Close\"></button><div class=\"pm-msheet p-glass\"><b>{}</b>{open}{toggle}<button class=\"pm-mcancel\">Cancel</button></div></div>", esc(name))
    }

    fn tile_sheet(&mut self, key: &str, name: &str) -> String {
        let home = self.home.get_or_insert_with(crate::home::Home::load);
        let at = home.place(key);
        let mut b = String::new();
        if let Some(group) = key.strip_prefix("group:") {
            b.push_str(&format!("<input id=\"pm-gname\" value=\"{}\" maxlength=\"20\" autocomplete=\"off\" aria-label=\"Group name\">", esc(group)));
            b.push_str(&send_btn("Rename", json!({ "type": "group_rename", "name": group }), Some("to"), false));
            b.push_str(&send_btn("Ungroup", json!({ "type": "group_dissolve", "name": group }), None, false));
        } else if let Some(group) = &at.group {
            b.push_str(&send_btn(&format!("Take out of {group}"), json!({ "type": "home_ungroup", "key": key }), None, true));
        } else {
            for g in home.groups() { b.push_str(&send_btn(&format!("Put in {g}"), json!({ "type": "home_group", "key": key, "group": g }), None, false)) }
            b.push_str("<div class=\"pm-mrow\"><input id=\"pm-gname\" placeholder=\"New group name\" maxlength=\"20\" autocomplete=\"off\">");
            b.push_str(&send_btn("Create", json!({ "type": "home_group", "key": key }), Some("group"), false));
            b.push_str("</div>");
        }
        if at.group.is_none() {
            // Every other screen by name (Joy Space shows them as doors), and a new one.
            for n in 0..home.screens() {
                if n == at.page { continue }
                let to = n as i32 - at.page as i32;
                b.push_str(&send_btn(&format!("Move to {}", home.name(n)), json!({ "type": "home_move", "key": key, "to": to }), None, false));
            }
            let alone = at.page + 1 == home.screens() && at.page > 0 && home.pages.get(at.page).is_some_and(|p| p.len() == 1);
            if !alone { b.push_str(&send_btn("Move to a new screen", json!({ "type": "home_new", "key": key }), None, false)) }
        }
        if let Some(package) = key.strip_prefix("pkg:") {
            b.push_str(&send_btn("Remove from home screen", json!({ "type": "pin", "package": package }), None, false));
        } else if key.starts_with("app:") || key.starts_with("web:") {
            b.push_str(&send_btn("Remove from home screen", json!({ "type": "home_remove", "key": key }), None, false));
        }
        format!("<div class=\"pm-menu\"><button class=\"pm-mscrim\" aria-label=\"Close\"></button><div class=\"pm-msheet p-glass\"><b>{}</b>{b}<button class=\"pm-mcancel\">Cancel</button></div></div>", esc(name))
    }

    fn call(&mut self, rt: &Runtime, svc: &str, method: &str, params: Value) -> Option<Value> {
        match ok(rt.call(svc, method, params)) {
            Ok(v) => Some(v),
            Err(e) => { self.toast = Some(e); None }
        }
    }

    /// Joy answers something asked (typed or said).
    fn ask(&mut self, rt: &Runtime, text: String, here: Option<usize>) {
        let text = text.trim().to_string();
        if text.is_empty() { return }
        if matches!(text.to_lowercase().trim_end_matches(['.', '!']), "new chat" | "clear chat" | "clear the chat" | "start over" | "start a new chat") {
            return self.act(rt, UiAction::ChatNew);
        }
        // An app or a skill a friend sent as a code: say what it is and ask before adding it.
        if text.contains("joyapp:") || text.contains("joyskill:") {
            let line = if let Some(m) = crate::made::from_code(&text) {
                self.chat_mut().push(Line::You("Pasted an app from a friend".into()));
                let q = format!("\"{}\" is an app someone made with their Joy. It runs closed off from the rest of your phone: no internet, no files, only what you type into it. Add it to your home screen?", m.name);
                self.offered = Some(Offer::App(m));
                Line::Confirm(q)
            } else if let Some((say, what)) = crate::made::skill_from_code(&text) {
                self.chat_mut().push(Line::You("Pasted a skill from a friend".into()));
                let q = format!("This is a skill someone taught their Joy. When you say \"{say}\", I would: {what} I still ask before anything is sent, called or paid. Add it?");
                self.offered = Some(Offer::Skill(say, what));
                Line::Confirm(q)
            } else {
                self.chat_mut().push(Line::You("Pasted a code from a friend".into()));
                Line::Joy("That code is cut short or damaged. Ask your friend to send it again, and paste all of it.".into())
            };
            self.chat_mut().push(line);
            return;
        }
        // JoyCreate's "Connect your phone" QR code: pair with that PC or cloud in one step.
        // The code holds a key, so it is never shown or kept in the chat.
        if text.contains("joy://pair") {
            self.chat_mut().push(Line::You("📷 Scanned the code from JoyCreate".into()));
            let said = match joy::Pair::find(&text) {
                Some(pair) => match rt.joy_pair(&pair) { Ok(s) => s, Err(e) => e },
                None => "That code from JoyCreate is incomplete. Make a new one in JoyCreate (Connect your phone) and scan it again.".into(),
            };
            self.joy_note = Some(said.clone());
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // Someone's Joy code, scanned or tapped: their chat opens, with their name on it.
        if pine_chat::person::is_code(&text) {
            match ok(rt.call("messages", "new", json!({ "to": text }))) {
                Ok(v) => {
                    self.chat_close();
                    self.app_page(rt, "messages", false);
                    self.toast = v["toast"].as_str().map(String::from);
                }
                Err(e) => {
                    self.chat_mut().push(Line::You("📷 Opened a Joy code".into()));
                    self.chat_mut().push(Line::Joy(e));
                }
            }
            return;
        }
        self.chat_mut().push(Line::You(text.clone()));
        // A joke, a coin, dice: answered here at once, with or without the PC.
        if let Some(said) = crate::fun::answer(&text) {
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // Joy Space by voice or typing: go to a screen, move an app, make a screen, a world, an avatar.
        if let Some(cmd) = crate::spacetalk::parse(&text) {
            if let Some(said) = self.space_talk(rt, cmd, here) {
                self.chat_mut().push(Line::Joy(said.clone()));
                // Close Joy so the space can be seen doing it; what she said shows on the home screen.
                self.chat_close();
                self.toast = Some(said);
                return;
            }
        }
        // "Scan a code": the camera reads a JoyCreate QR (connect, join a team, join a meeting).
        if matches!(text.trim().trim_end_matches(['.', '!']).to_lowercase().as_str(), "scan" | "scan a code" | "scan code" | "scan qr" | "scan a qr code" | "scan qr code" | "scan the code" | "open the scanner" | "open scanner") {
            let said = match pine_hal::host::installed().map(|p| p.call("scan.open", json!({}))) {
                Some(Ok(_)) => "Point the camera at a friend's Joy code, or a code in JoyCreate.".to_string(),
                Some(Err(e)) => e,
                None => "Scanning works on the phone.".into(),
            };
            self.chat_mut().push(Line::Joy(said));
            self.chat_close();
            return;
        }
        // A device link from JoyCreate Chat (`joylink-…`): this phone takes the PC's chat address.
        if let Some(link) = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')).find(|w| w.starts_with("joylink-")) {
            let said = match ok(rt.call("messages", "link", json!({ "link": link }))) {
                Ok(v) => v["toast"].as_str().unwrap_or("Linking with your other device.").to_string(),
                Err(e) => e,
            };
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // A Joy Meet invite: join the meeting, peer to peer with the host's PC.
        if text.contains("joymeet-") {
            let said = match ok(rt.call("messages", "meet", json!({ "invite": text }))) {
                Ok(v) => {
                    let title = v["title"].as_str().unwrap_or("Joy Meet").to_string();
                    match pine_hal::host::installed().map(|p| p.call("meet.open", json!({ "url": v["url"], "title": title }))) {
                        Some(Ok(_)) => format!("Joining {title}."),
                        Some(Err(e)) => e,
                        None => "Joy Meet opens on the phone.".into(),
                    }
                }
                Err(e) => e,
            };
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // A Team Channels invite from JoyCreate: its channels join Messages.
        if pine_chat::team::Invite::find(&text).is_some() {
            match ok(rt.call("messages", "new", json!({ "to": text }))) {
                Ok(v) => {
                    let name = v["name"].as_str().unwrap_or("the team").to_string();
                    self.chat_mut().push(Line::Joy(format!("You're in {name}. It's in Messages, and it fills in as the team's devices come online.")));
                    self.chat_close();
                    self.app_page(rt, "messages", false);
                }
                Err(e) => self.chat_mut().push(Line::Joy(e)),
            }
            return;
        }
        // A friend's Joy Space invite: go visit.
        if let Some(link) = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')).find(|w| w.starts_with("joyspace-") && w.len() > 20) {
            self.visit = Some(link.chars().take(6000).collect());
            self.chat_mut().push(Line::Joy("Let's go visit! 🚀".into()));
            self.chat_close();
            self.cue(json!({ "visit": true }));
            return;
        }
        // A Joy Share link someone sent: the PC gets it, and a Done card opens it.
        if let Some(link) = share_link(&text) {
            let what = share_name(&link).unwrap_or_else(|| "the share".into());
            let line = match joy::share_get(&link) {
                Ok(id) => {
                    let mut tasks = self.atom.take().unwrap_or_else(load_atom);
                    tasks.retain(|t| t.id != format!("share:{id}"));
                    tasks.insert(0, AtomTask { id: format!("share:{id}"), request: format!("get {what} with Joy Share"), status: "running".into(), summary: String::new(), waiting_on: None, told: false, ask: None, made: Vec::new(), saved: Vec::new(), gone: false, pinged: false });
                    tasks.truncate(12);
                    save_atom(&tasks);
                    self.atom = Some(tasks);
                    self.atom_checked = None;
                    format!("Your PC is getting {what} with Joy Share, straight from the people who have it. I'll tell you here when it's ready to open.")
                }
                Err(e) => format!("I couldn't get that share. {e}"),
            };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // "Make me an app that…": App Builder on the PC builds it; it arrives in the Joy Store.
        if let Some(job) = app_request(&text) {
            // First right here: the AI on the PC writes a small app in a minute or two, and it opens
            // on this phone. Asked for App Builder by name, or if that fails, the bigger build on the PC.
            if !text.to_lowercase().contains("app builder") {
                if let Ok(said) = self.make_app(text.trim().trim_end_matches(['.', '!', '?'])) {
                    // Her words stay in the chat; the chat steps aside so the new app is what's on screen.
                    self.chat_mut().push(Line::Joy(said.clone()));
                    self.chat_close();
                    self.toast = Some(said);
                    return;
                }
            }
            let line = match self.hand_to_pc(rt, &job) {
                Ok(false) => SAVED_FOR_PC.to_string(),
                Ok(true) => "I'm building that app on your PC with App Builder. When it's ready it shows up in your Joy Store here, and I'll tell you.".to_string(),
                Err(e) => format!("I couldn't start building that app. {e}"),
            };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // A job for ATOM goes to the PC as a task, not to the chat model.
        if let Some(job) = for_atom(&text) {
            let line = match self.hand_to_pc(rt, &job) {
                Ok(false) => SAVED_FOR_PC.to_string(),
                Ok(true) => "I've handed that to ATOM on your PC. It asks you before anything is sent or anyone is called. I'll tell you here when it's done, and you can follow it on your rundown.".to_string(),
                Err(e) => format!("I couldn't hand that to ATOM. {e}"),
            };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        if let Some(said) = missed(&text) {
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // With an app of theirs open, "make the buttons bigger" changes that app.
        if let Some(id) = self.made_open.clone().filter(|_| matches!(self.page, Some(Page::Soon { .. })) && changes_app(&text)) {
            let line = self.change_app(&id, &text);
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // "Keep that as a skill called heading home": the job Joy just did, by its new name.
        if let Some(words) = crate::made::keep_as(&text) {
            let line = match (&self.last_job, words.is_empty()) {
                (None, _) => "There's nothing to keep yet. Ask me to do the job once, then say \"keep that as a skill called\" and the words you want to use.".to_string(),
                (Some(_), true) => "What should I call it? Say \"keep that as a skill called\" and the words you want to use, like \"heading home\".".to_string(),
                (Some(job), false) => match ok(rt.call("routines", "add", json!({ "when": format!("when I say {words}"), "do": job, "name": words }))) {
                    Ok(_) => format!("Kept. Say \"{words}\" and I'll do it again: {job} You can see it, or send it to a friend, in Settings under Routines and skills."),
                    Err(e) => format!("I couldn't keep that. {e}"),
                },
            };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // "Open the time zone settings": the phone's own screen for it (Android).
        if let Some((page, name)) = settings_ask(&text).filter(|_| pine_hal::host::installed().is_some_and(|p| p.name() == "android")) {
            let said = match pine_hal::host::installed().map(|p| p.call("settings.open", json!({ "page": page }))) {
                Some(Ok(_)) => format!("Here's {name} in your phone's settings."),
                Some(Err(e)) => e,
                None => String::new(),
            };
            self.chat_mut().push(Line::Joy(said));
            return;
        }
        // Directions and music go to the phone's own apps. If none can take it, Joy answers as usual.
        if let Some((method, mut args, said)) = handoff(&text) {
            // "Home", "work", "the gym": where Joy remembers they are (Settings > What Joy remembers).
            if method == "intent.navigate" {
                let place = args["to"].as_str().unwrap_or("").to_string();
                if let Some(to) = ok(rt.call("memory", "where", json!({ "name": place }))).ok().and_then(|v| v["to"].as_str().map(String::from)) {
                    args["to"] = json!(to);
                } else if place == "home" {
                    self.chat_mut().push(Line::Joy("I don't know where home is yet. Next time you're there, say \"remember this place as home\", or tell me your address.".into()));
                    return;
                }
            }
            if pine_hal::host::installed().map(|p| p.call(method, args)).is_some_and(|r| r.is_ok()) {
                self.chat_mut().push(Line::Joy(said));
                return;
            }
        }
        // "Video call Sam" on both phones; "FaceTime Mom", "FaceTime audio Dad" on iPhone.
        // The name comes from Contacts. iPhone: FaceTime's own screen places the call
        // (number first, then email). Android: the phone app places a video call
        // to the number, where the carrier or the phone offers one.
        if let Some(host) = pine_hal::host::installed().filter(|p| matches!(p.name(), "ios" | "android")) {
            let ios = host.name() == "ios";
            let t = text.trim().trim_end_matches(['.', '!', '?']).to_string();
            let l = t.to_lowercase();
            let words: &[&str] = if ios {
                &["facetime audio with ", "facetime audio ", "facetime with ", "facetime ", "video call with ", "video call ", "video chat with ", "video chat "]
            } else {
                &["video call with ", "video call ", "video chat with ", "video chat ", "videocall "]
            };
            let hit = words.iter().find(|p| l.starts_with(**p)).map(|p| (p.contains("audio"), t[p.len()..].trim().to_string()));
            if let Some((audio, who)) = hit.filter(|(_, w)| !w.is_empty()) {
                let found = ok(rt.call("contacts", "lookup", json!({ "query": who }))).ok()
                    .and_then(|v| v.as_array().and_then(|a| a.first().cloned()));
                let (name, to) = match &found {
                    Some(c) => {
                        let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
                        (s("name"), if s("phone").is_empty() && ios { s("email") } else { s("phone") })
                    }
                    None => (who.clone(), if who.chars().any(|c| c.is_ascii_digit()) || (ios && who.contains('@')) { who.clone() } else { String::new() }),
                };
                let said = if to.is_empty() {
                    if ios { format!("I don't have a number or email for {who}. Add them in Contacts and I'll FaceTime them.") }
                    else { format!("I don't have a number for {who}. Add them in Contacts and I'll video call them.") }
                } else {
                    let method = if ios { "intent.facetime" } else { "intent.videocall" };
                    match host.call(method, json!({ "to": to, "audio": audio })) {
                        Ok(_) if ios => format!("Calling {name} on FaceTime."),
                        Ok(_) => format!("Video calling {name}."),
                        Err(e) => e,
                    }
                };
                self.chat_mut().push(Line::Joy(said));
                return;
            }
        }
        // An email: Joy writes it (with the PC) or takes the words as they are (offline),
        // and the phone's mail app opens with it ready. Sending stays the owner's tap.
        if let (Some((who, about)), Some(phone)) = (email_request(&text), pine_hal::host::installed()) {
            let to = email_for(rt, &who);
            let online = ok(rt.call("system", "info", Value::Null)).map(|i| !i["ai"].as_str().unwrap_or("local").starts_with("local")).unwrap_or(false);
            let written = (online && !about.is_empty()).then(|| joy::write(
                "You write short, friendly emails for the phone's owner. Answer with only the email body: no subject line, no placeholders like [Name], no Markdown. Sign off without a name.",
                &format!("Write an email to {who} about: {about}"))).and_then(Result::ok);
            let subject = { let mut c = about.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() };
            let subject: String = subject.chars().take(70).collect();
            let body = written.clone().unwrap_or_else(|| about.clone());
            let args = json!({ "to": to.clone().unwrap_or_default(), "subject": subject, "body": body });
            // When the owner let this phone send mail through the PC, Joy shows the email and sends it on a tap.
            let can_send = to.as_ref().filter(|_| online).map(|a| joy::mail_check(a, &subject, &body));
            // Why Joy can't send it herself, when the PC said so in words the owner can act on.
            let why_not = match &can_send { Some(Err(e)) if e.contains("API Gateway") || e.contains("Email page") => Some(e.clone()), _ => None };
            if let Some(Ok(from)) = can_send {
                let with = |kind: &str| { let mut a = args.clone(); a["type"] = json!(kind); a.to_string() };
                self.chat_mut().push(Line::Done {
                    title: format!("Email to {who}"),
                    text: format!("From {from}\nTo {}\nSubject: {subject}\n\n{body}", to.as_deref().unwrap_or("")),
                    buttons: vec![("Send it".into(), with("mail_send")), ("Open in mail app".into(), with("mail_open")), ("Not now".into(), with("mail_drop"))],
                });
                return;
            }
            let line = match phone.call("intent.email", args) {
                Ok(_) => {
                    let mut said = match &to { Some(a) => format!("Your email to {who} ({a}) is ready in your mail app."), None => format!("Your email is ready in your mail app. I couldn't find {who}'s email address in Contacts, so add it in the To line.") };
                    said.push_str(if written.is_some() { " I wrote it for you: check it and tap Send." } else if online || about.is_empty() { " Check it and tap Send." } else { " I'm offline, so I put in your words as they are. Check it and tap Send; it goes out when you have signal." });
                    if let Some(why) = &why_not { said.push_str(&format!("\n\nI could send it for you myself, but your PC said: {why}")) }
                    said
                }
                Err(e) => format!("I couldn't open your mail app: {e}"),
            };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // One of the phone's own apps, by name: open it straight away.
        if let Some((name, package)) = named_app(&text) {
            let line = match launch(&package) { Ok(()) => format!("Opening {name}."), Err(e) => format!("Sorry, {name} didn't open: {e}") };
            self.chat_mut().push(Line::Joy(line));
            return;
        }
        // Asked from on top of another app: Joy is told which, so "this" and "here" mean that app.
        let note = self.over.take().map(|app| format!("The owner called you up on top of the app \"{app}\", which is still on the screen behind you. \"This\", \"here\" and \"this screen\" mean what that app is showing; the tool screen.read shows it to you.")).unwrap_or_default();
        self.last_job = Some(text.clone());
        self.agent(rt, "ask", if note.is_empty() { json!({ "text": text }) } else { json!({ "text": text, "note": note }) });
    }

    /// Hands text to the phone's share sheet (a file stands in on the test page).
    fn share_out(&mut self, text: &str, done: &str) {
        let sent = match pine_hal::host::installed() {
            Some(p) => p.call("intent.share", json!({ "text": text })).map(|_| ()),
            None => std::env::var("PINEOS_TEST_SHARE").map_err(|_| "Sharing works from a phone.".to_string()).and_then(|f| std::fs::write(f, text).map_err(|e| e.to_string())),
        };
        self.toast = Some(match sent { Ok(()) => done.to_string(), Err(e) => format!("That didn't share. {e}") });
    }

    /// Builds the app the owner asked for and opens it. Returns what Joy says.
    fn make_app(&mut self, about: &str) -> Result<String, String> {
        pine_agent::stream::step("Working out what your app needs");
        pine_agent::stream::step("Writing it on your PC. This can take a minute or two");
        match crate::made::make(about, joy::write) {
            Ok(m) => {
                pine_agent::stream::step("Putting it on your home screen");
                let said = format!("\"{}\" is ready and on your home screen. Open it and try it. To change anything, open it and tell me, like \"make the buttons bigger\".", m.name);
                self.made_open = Some(m.id.clone());
                self.page = Some(Page::Soon { name: m.name });
                Ok(said)
            }
            Err(e) => Err(e),
        }
    }

    /// Changes an app in the owner's words. Returns what Joy says.
    fn change_app(&mut self, id: &str, what: &str) -> String {
        let Some(mut m) = crate::made::get(id) else { return "That app isn't on this phone any more.".into() };
        pine_agent::stream::step(&format!("Changing {} on your PC", m.name));
        match crate::made::change(&mut m, what, joy::write) {
            Ok(()) => {
                if matches!(self.page, Some(Page::Soon { .. })) && self.made_open.as_deref() == Some(id) { self.page = Some(Page::Soon { name: m.name.clone() }) }
                format!("Done. Have a look at {}. If it isn't right, tap \"Undo last change\" under it.", m.name)
            }
            Err(e) => format!("I couldn't change it, so {} is as it was. {}", m.name, made_why(&e)),
        }
    }

    /// Start a job on the PC (ATOM) and follow it on the rundown and in Joy Space.
    /// `false`: the PC couldn't be reached, so the job is saved for when it is back.
    fn hand_to_pc(&mut self, rt: &Runtime, job: &str) -> Result<bool, String> {
        match joy::atom_start(job) {
            Ok(id) => { self.pc_started(id, job); Ok(true) }
            Err(e) if joy::never_reached(&e) => ok(rt.call("later", "save", json!({ "text": job, "pc": true }))).map(|_| false)
                .map_err(|why| format!("I can't reach it right now, and I couldn't save the job either: {why}")),
            Err(e) => Err(e),
        }
    }

    /// The PC has this job: follow it.
    pub fn pc_started(&mut self, id: String, job: &str) {
        let mut tasks = self.atom.take().unwrap_or_else(load_atom);
        tasks.insert(0, AtomTask { id, request: job.to_string(), status: "running".into(), summary: String::new(), waiting_on: None, told: false, ask: None, made: Vec::new(), saved: Vec::new(), gone: false, pinged: false });
        tasks.truncate(12);
        save_atom(&tasks);
        self.atom = Some(tasks);
        self.atom_checked = None;
    }

    fn agent(&mut self, rt: &Runtime, method: &str, params: Value) {
        let line = match ok(rt.call("agent", method, params)) {
            Ok(o) if o["kind"] == "needs_confirmation" => Line::Confirm(o["prompt"].as_str().unwrap_or("").into()),
            Ok(o) => {
                // Joy decided this needs the PC (tool pc.do): ATOM does it there. The owner
                // only ever asks Joy.
                let jobs: Vec<String> = o["actions"].as_array().into_iter().flatten()
                    .filter(|a| a["name"] == "pc.do").filter_map(|a| a["args"]["job"].as_str().map(str::trim).filter(|j| j.len() > 2).map(String::from)).take(2).collect();
                let (mut failed, mut saved) = (None, false);
                for job in &jobs { match self.hand_to_pc(rt, job) { Ok(started) => saved |= !started, Err(e) => failed = Some(e) } }
                if let Some(e) = failed {
                    self.chat_mut().push(Line::Joy(format!("I couldn't start that on your PC. {e}")));
                    return;
                }
                // Joy said it's being done on the PC, but the PC is out of reach.
                if saved {
                    self.chat_mut().push(Line::Joy(SAVED_FOR_PC.into()));
                    return;
                }
                // The apps Joy used: ATOM walks over to them in Joy Space.
                let walk: Vec<Value> = o["actions"].as_array().into_iter().flatten().filter_map(|a| used_app(a["name"].as_str()?)).take(3)
                    .map(|(key, say)| json!({ "key": key, "say": say })).collect();
                if !walk.is_empty() { self.cue(json!({ "walk": walk })) }
                Line::Joy(o["text"].as_str().unwrap_or("").into())
            }
            Err(e) => Line::Joy(format!("Sorry, that failed: {e}")),
        };
        self.chat_mut().push(line);
    }

    fn plan_page(&mut self, rt: &Runtime) {
        if let Some(v) = self.call(rt, "carrier", "plan", Value::Null) {
            self.page = Some(Page::Plan { plan: PlanView::from_bus(&v) });
        }
    }

    /// Show (or redraw) a built-in app.
    fn app_page(&mut self, rt: &Runtime, app: &str, fresh: bool) {
        if let Some(view) = self.call(rt, app, "view", json!({ "fresh": fresh })).as_ref().and_then(View::from_bus) {
            self.page = Some(Page::App { view });
        }
    }

    fn open_app(&self) -> Option<&'static str> {
        match &self.page { Some(Page::App { view }) => Some(view.app()), _ => None }
    }

    /// Show (or redraw) the Phone screen: recent calls, contacts and the keypad.
    fn phone_page(&mut self, rt: &Runtime, fresh: bool) {
        if let Some(view) = self.call(rt, "phone", "book", json!({ "fresh": fresh })).and_then(|v| serde_json::from_value(v).ok()) {
            self.page = Some(Page::Phone { view });
        }
    }

    /// Ask Joy without the screen (Siri, a Shortcut): the answer in words, and
    /// whether Joy has to be opened to finish (a Yes / Not now, a Done card).
    pub fn ask_aloud(&mut self, rt: &Runtime, text: &str) -> (String, bool) { self.ask_over(rt, text, None, false) }

    /// The same from Joy's small card on top of another app (Android). `app`: the
    /// app underneath; `aloud`: the phone's voice says the answer as it arrives.
    pub fn ask_over(&mut self, rt: &Runtime, text: &str, app: Option<&str>, aloud: bool) -> (String, bool) {
        let was_open = self.chat.is_some();
        self.over = app.filter(|a| !a.trim().is_empty()).map(String::from);
        self.act(rt, UiAction::Ask { text: text.into(), here: None, quiet: true, aloud });
        self.over = None;
        if !was_open { if let Some(t) = self.toast.take() { return (t, false) } }
        let said = self.chat.as_ref().and_then(|c| c.iter().rev().find_map(|l| match l { Line::Joy(t) | Line::Confirm(t) => Some(t.clone()), _ => None })).unwrap_or_default();
        (said, true)
    }

    /// Joy's last line is a question that needs a tap on Yes or Not now.
    pub fn wants_yes(&self) -> bool { matches!(self.chat.as_ref().and_then(|c| c.last()), Some(Line::Confirm(_))) }

    /// Yes or Not now, tapped on Joy's small card: what she says next, and whether more needs Joy open.
    pub fn answer_over(&mut self, rt: &Runtime, yes: bool) -> (String, bool) {
        self.act(rt, UiAction::Confirm { yes });
        let said = self.chat.as_ref().and_then(|c| c.iter().rev().find_map(|l| match l { Line::Joy(t) | Line::Confirm(t) => Some(t.clone()), _ => None })).unwrap_or_default();
        let more = matches!(self.chat.as_ref().and_then(|c| c.last()), Some(Line::Confirm(_)));
        if !more { self.chat_close() }
        (said, more)
    }

    pub fn act(&mut self, rt: &Runtime, a: UiAction) {
        let a_kind = match &a { UiAction::MailSend { .. } => MailKind::Send, UiAction::MailOpen { .. } => MailKind::Open, _ => MailKind::Drop };
        // A toast stays for one background refresh (about three seconds).
        // (A time the page reports is no action of the owner's: what is on screen stays.)
        if let UiAction::Timed { wait } = a { return crate::speed::voiced(wait) }
        if a != UiAction::Refresh || std::mem::take(&mut self.toast_seen) { self.toast = None }
        // Opening a PineOS app from All apps (Writer...) puts the app in front.
        if matches!(a, UiAction::Open { .. }) { self.drawer = None }
        match a {
            UiAction::Refresh => {}
            UiAction::AllApps => match phone_apps() {
                Ok(apps) => self.drawer = Some(apps),
                Err(e) => self.toast = Some(e),
            },
            UiAction::Launch { package } => {
                self.open_group = None;
                self.drawer = None;
                self.menu = None;
                if let Err(e) = launch(&package) { self.toast = Some(e) }
            }
            UiAction::AppMenu { package } => {
                let pins = self.pins.get_or_insert_with(load_pins);
                self.menu = self.drawer.iter().flatten().chain(pins.iter()).find(|(_, p)| *p == package).cloned();
            }
            UiAction::Back if self.menu.is_some() || self.tile_menu.is_some() || self.key_menu.is_some() => { self.menu = None; self.tile_menu = None; self.key_menu = None }
            UiAction::KeyMenu { key, name } => self.key_menu = Some((key, name)),
            UiAction::HomeRemove { key } => {
                self.tile_menu = None;
                self.key_menu = None;
                if let Some(package) = key.strip_prefix("pkg:") { return self.act(rt, UiAction::Pin { package: package.into(), page: 0 }) }
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.remove(&key);
                home.save();
                self.toast = Some(format!("{} is off your home screen. It's still in All apps.", self.key_name(&key)));
            }
            UiAction::HomeAdd { key, page } => {
                self.key_menu = None;
                self.drawer = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                let page = page.min(home.screens() - 1);
                home.add(&key, page, extra_tile(&key));
                home.save();
                self.toast = Some(format!("{} is on your home screen.", self.key_name(&key)));
            }
            UiAction::TileMenu { key, name } => self.tile_menu = Some((key, name)),
            UiAction::GroupOpen { name } => self.open_group = Some(name),
            UiAction::Back if self.open_group.is_some() && self.page.is_none() && self.chat.is_none() => self.open_group = None,
            UiAction::HomeMove { key, to } => {
                self.tile_menu = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                let page = (home.place(&key).page as i32 + to).max(0) as usize;
                home.move_to(&key, page);
                home.save();
            }
            UiAction::ScreenName { page, name } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.name_screen(page, &name);
                home.save();
            }
            UiAction::ScreenTheme { page, theme } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.theme_screen(page, &theme);
                home.save();
            }
            UiAction::SetAvatar { name } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                if let Some((id, label)) = crate::home::AVATARS.iter().find(|a| a.0 == name) {
                    home.avatar = if *id == "atom" { String::new() } else { id.to_string() };
                    home.save();
                    self.toast = Some(format!("Hi, I'm {label}!"));
                    self.cue(json!({ "hello": true }));
                }
            }
            UiAction::SetOutfit { slot, item } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                if home.wear(&slot, &item) { home.save(); }
            }
            UiAction::HomeStyle { classic } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.classic = classic;
                home.save();
                self.toast = Some(if classic { "Regular screen. Tap ✨ Joy Space to go back.".into() } else { "Welcome back to Joy Space!".into() });
            }
            UiAction::HomeTidy { page } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.tidy_screen(page);
                home.save();
            }
            UiAction::HomeSpots { spots } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.put(spots);
                home.save();
            }
            UiAction::HomeNew { key } => {
                self.tile_menu = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                // A tile already alone on the last screen stays where it is.
                let last = home.screens() - 1;
                let alone = home.place(&key).page == last && last > 0 && home.pages.get(last).is_some_and(|p| p.len() == 1);
                if !alone { home.move_to(&key, home.screens()); home.save(); }
                self.toast = Some(format!("It's on {}.", self.home.as_ref().map_or_else(|| "Screen 2".into(), |h| h.name(h.place(&key).page))));
            }
            UiAction::HomeGroup { key, group } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                match home.group(&key, &group) {
                    Ok(name) => { home.save(); self.tile_menu = None; self.toast = Some(format!("Added to {name}.")) }
                    Err(e) => self.toast = Some(e),
                }
            }
            UiAction::HomeJoin { key, onto } => {
                let names = self.app_names(false);
                let name_of = |k: &str| names.iter().find(|(_, key)| key == k).map(|(n, _)| n.clone()).unwrap_or_default();
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                let made = match onto.strip_prefix("group:") {
                    Some(g) => home.group(&key, g).map(|n| (n, false)),
                    None => {
                        let at = home.spots.get(&onto).copied();
                        let name = crate::home::group_name(&name_of(&key), &name_of(&onto), &home.groups());
                        home.group(&onto, &name).and_then(|n| home.group(&key, &n).map(|n| (n, true))).inspect(|(n, _)| {
                            if let Some(xz) = at { home.spots.insert(format!("group:{n}"), xz); }
                        })
                    }
                };
                match made {
                    Ok((n, new)) => {
                        home.save();
                        self.toast = Some(if new { format!("Made a {n} group. Hold it to rename it.") } else { format!("Added to {n}.") });
                        self.cue(json!({ "face": format!("group:{n}"), "join": format!("group:{n}") }));
                    }
                    Err(e) => self.toast = Some(e),
                }
            }
            UiAction::GardenAdd { from, b64 } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                match home.plant(&from, &b64) {
                    Ok(n) => {
                        home.save();
                        self.toast = Some(if n == 1 { "Planted in your Memory Garden!".into() } else { format!("Planted {n} photos in your Memory Garden!") });
                        self.cue(json!({ "go": 0, "garden": true }));
                    }
                    Err(e) => self.toast = Some(e),
                }
            }
            UiAction::GardenRemove { id } => {
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.unplant(&id);
                home.save();
            }
            UiAction::SpaceShare { link } => {
                if !link.starts_with("joyspace-") || link.len() > 6000 { return }
                let text = format!("Come visit my Joy Space! Paste this into Joy on your PineOS phone:\n{link}");
                match pine_hal::host::installed() {
                    Some(p) => if let Err(e) = p.call("intent.share", json!({ "text": text })) { self.toast = Some(format!("I couldn't open sharing. {e}")) },
                    None => self.toast = Some("Invite ready to share.".into()),
                }
            }
            UiAction::VisitEnd => { self.visit = None; self.cue(json!({ "hello": true })); self.toast = Some("Home sweet home!".into()) }
            UiAction::HomeUngroup { key } => {
                self.tile_menu = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.ungroup(&key);
                home.save();
                if self.open_group.as_ref().is_some_and(|g| !home.groups().contains(g)) { self.open_group = None }
            }
            UiAction::GroupRename { name, to } => {
                self.open_group = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                match home.rename(&name, &to) {
                    Ok(()) => { home.save(); self.tile_menu = None }
                    Err(e) => self.toast = Some(e),
                }
            }
            UiAction::LaterDrop { id } => {
                self.toast = Some(match ok(rt.call("later", "drop", json!({ "id": id }))) { Ok(v) => v["text"].as_str().unwrap_or("OK.").to_string(), Err(e) => e });
            }
            UiAction::AtomDone { id } => {
                let mut tasks = self.atom.take().unwrap_or_else(load_atom);
                tasks.retain(|t| t.id != id);
                save_atom(&tasks);
                self.atom = Some(tasks);
                let mine = json!({ "type": "atom_done", "id": id }).to_string();
                if let Some(chat) = self.chat.as_mut() {
                    chat.retain(|l| !matches!(l, Line::Done { buttons, .. } if buttons.iter().any(|(_, a)| *a == mine)));
                }
            }
            UiAction::ShareMenu { id } => {
                let tasks = self.atom.get_or_insert_with(load_atom);
                let card = tasks.iter().find(|t| t.id == id).and_then(share_menu);
                match card {
                    Some(card) => if let Some(chat) = self.chat.as_mut() {
                        chat.retain(|l| !matches!(l, Line::Done { buttons, .. } if buttons.iter().any(|(_, a)| a.contains("share_menu_close"))));
                        chat.push(card);
                    },
                    None => self.say("That isn't on your phone or PC any more, so there's nothing to share.".into()),
                }
            }
            UiAction::ShareMenuClose => {
                if let Some(chat) = self.chat.as_mut() {
                    chat.retain(|l| !matches!(l, Line::Done { buttons, .. } if buttons.iter().any(|(_, a)| a.contains("share_menu_close"))));
                }
            }
            UiAction::OpenSaved { app, path } => {
                let res = if app == "files" { rt.call("files", "open", json!({ "path": path })) } else { rt.call(&app, "open", json!({ "path": path })) };
                match res {
                    Response::Ok { .. } => {
                        if self.chat.is_some() { self.chat_close() }
                        return self.act(rt, UiAction::Open { app });
                    }
                    Response::Error { message } => self.say(format!("I couldn't open {path}. {message}")),
                }
            }
            UiAction::SendFile { path, name } => {
                let full = files_root().join(&path);
                let said = if !full.is_file() || path.contains("..") { Some(format!("{path} isn't on your phone any more.")) } else {
                    match pine_hal::host::installed() {
                        Some(p) => p.call("intent.share_file", json!({ "path": full.to_string_lossy(), "name": name, "text": format!("{name}, made with Joy") })).err().map(|e| format!("I couldn't open sharing. {e}")),
                        None => Some(format!("Sending {name} works on a real phone.")),
                    }
                };
                if let Some(said) = said { self.say(said) }
            }
            UiAction::Link { url } => {
                let said = if !(url.starts_with("https://") || url.starts_with("http://")) { Some("That isn't a web link.".to_string()) } else {
                    match pine_hal::host::installed() {
                        Some(p) => p.call("browser.open", json!({ "url": url })).err().map(|e| format!("I couldn't open that link. {e}")),
                        None => Some("Links open on a real phone.".into()),
                    }
                };
                if let Some(said) = said { self.say(said) }
            }
            UiAction::JoyShare { open, kind, name } => {
                let said = match joy::share_make(&open, &kind) {
                    Ok(v) => {
                        // A short link when the PC made one: easy to tap, read out or type.
                        let link = v["short"].as_str().filter(|l| !l.is_empty()).or(v["link"].as_str()).unwrap_or("");
                        let text = if link.starts_with("https://") { format!("{name}, made with Joy. Tap to get it with Joy Share:\n{link}") }
                            else { format!("{name}, made with Joy. To get it, open Joy and paste this Joy Share link:\n{link}") };
                        match pine_hal::host::installed() {
                            Some(p) => p.call("intent.share", json!({ "text": text })).err().map(|e| format!("I couldn't open sharing. {e}")),
                            None => Some(format!("Your Joy Share link: {link}")),
                        }
                    }
                    Err(e) => Some(format!("I couldn't make a Joy Share link. {e}")),
                };
                if let Some(said) = said { self.say(said) }
            }
            UiAction::ShareOut { text } => {
                let said = match pine_hal::host::installed() {
                    Some(p) => p.call("intent.share", json!({ "text": text })).err().map(|e| format!("I couldn't open sharing. {e}")),
                    None => Some("Sharing works on a real phone.".into()),
                };
                if let Some(said) = said { self.say(said) }
            }
            UiAction::GetApp { name } => {
                if let Some(Err(e)) = pine_hal::host::installed().map(|p| p.call("intent.store", json!({ "query": name.trim() }))) { self.toast = Some(e) }
            }
            UiAction::Sort { key, to } => {
                let t = self.triage.get_or_insert_with(load_triage);
                if to != "joy" { self.drafts.lock().unwrap().remove(&key); }
                if to == "mine" || to == "skip" || to == "joy" { t.insert(key, to); } else { t.remove(&key); }
                save_triage(t);
            }
            UiAction::DraftAgain { key } => { self.drafts.lock().unwrap().remove(&key); }
            UiAction::DraftSend { key, text } => {
                let text = text.trim().to_string();
                if text.is_empty() { self.toast = Some("There's nothing to send yet.".into()); return }
                let sent = match pine_hal::host::installed() {
                    Some(p) => p.call("notifications.reply", json!({ "key": key, "text": text })).map(|_| ()),
                    // The test page: write down what would have been sent.
                    None => std::env::var("PINEOS_TEST_NOTES").map_err(|_| "Replies are sent from a phone.".to_string())
                        .and_then(|f| std::fs::write(format!("{f}.sent"), json!({ "key": key, "text": text }).to_string()).map_err(|e| e.to_string())),
                };
                match sent {
                    Ok(()) => {
                        let who = self.phone_items.iter().find(|n| n.key == key).map(|n| if n.title.is_empty() { n.app.clone() } else { n.title.clone() }).unwrap_or_else(|| "them".into());
                        self.toast = Some(format!("Reply sent to {who}."));
                        self.drafts.lock().unwrap().insert(key, Draft { state: "sent", text });
                    }
                    Err(e) => self.toast = Some(format!("That didn't send. {e}")),
                }
            }
            UiAction::MailSend { to, subject, body } | UiAction::MailOpen { to, subject, body } | UiAction::MailDrop { to, subject, body } => {
                let kind = match &a_kind { MailKind::Send => "mail_send", MailKind::Open => "mail_open", MailKind::Drop => "mail_drop" };
                let said = match a_kind {
                    MailKind::Send => match joy::mail_send(&to, &subject, &body) {
                        Ok(()) => Some(format!("Sent to {to}.")),
                        // The card stays so the owner can try again or open it in the mail app.
                        Err(e) => { self.say(format!("That didn't send. {e}")); return }
                    },
                    MailKind::Open => match pine_hal::host::installed().map(|p| p.call("intent.email", json!({ "to": to, "subject": subject, "body": body }))) {
                        Some(Ok(_)) => Some("It's open in your mail app. Check it and tap Send there.".to_string()),
                        Some(Err(e)) => { self.say(format!("I couldn't open your mail app: {e}")); return }
                        None => { self.say("There's no mail app here.".into()); return }
                    },
                    MailKind::Drop => Some("OK, I didn't send it.".to_string()),
                };
                let mine = json!({ "to": to, "subject": subject, "body": body, "type": kind }).to_string();
                if let Some(chat) = self.chat.as_mut() {
                    chat.retain(|l| !matches!(l, Line::Done { buttons, .. } if buttons.iter().any(|(_, a)| *a == mine)));
                }
                if let Some(s) = said { self.say(s) }
            }
            UiAction::AtomAnswer { ask, allow } => {
                match joy::atom_answer(ask, allow) {
                    Ok(()) => {
                        self.toast = Some(if allow { "Allowed. ATOM is carrying on.".into() } else { "OK, ATOM won't do that.".into() });
                        if let Some(tasks) = self.atom.as_mut() {
                            for t in tasks.iter_mut().filter(|t| t.ask.as_ref().is_some_and(|a| a.0 == ask)) { t.ask = None; t.status = "running".into(); t.waiting_on = None; }
                        }
                        self.atom_checked = None;
                    }
                    Err(e) => self.toast = Some(e),
                }
            }
            UiAction::SkipClear => {
                let t = self.triage.get_or_insert_with(load_triage);
                if let Some(p) = pine_hal::host::installed() {
                    for key in t.iter().filter(|(_, v)| *v == "skip").map(|(k, _)| k.clone()) { let _ = p.call("notifications.dismiss", json!({ "key": key })); }
                }
                t.retain(|_, v| v != "skip");
                save_triage(t);
            }
            UiAction::NoteDone { key } => { if let Some(p) = pine_hal::host::installed() { let _ = p.call("notifications.dismiss", json!({ "key": key })); } }
            UiAction::GroupDissolve { name } => {
                self.tile_menu = None;
                self.open_group = None;
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                home.dissolve(&name);
                home.save();
            }
            UiAction::Pin { package, page } => {
                self.menu = None;
                self.tile_menu = None;
                let key = format!("pkg:{package}");
                let home = self.home.get_or_insert_with(crate::home::Home::load);
                let mut pins = self.pins.take().unwrap_or_else(load_pins);
                if let Some(i) = pins.iter().position(|(_, p)| *p == package) {
                    let (name, _) = pins.remove(i);
                    home.forget(&key);
                    home.save();
                    self.toast = Some(format!("{name} is off your home screen."));
                } else if pins.len() >= 80 {
                    self.toast = Some("Your home screen is full. Press and hold an app there to take it off.".into());
                } else if let Some((name, _)) = self.drawer.as_ref().and_then(|d| d.iter().find(|(_, p)| *p == package)).cloned() {
                    self.toast = Some(format!("{name} is on your home screen."));
                    pins.push((name, package));
                    // It lands on the screen the owner was looking at.
                    if page > 0 { home.move_to(&key, page.min(home.screens() - 1)); home.save(); }
                    self.drawer = None;
                }
                let _ = std::fs::write(pins_path(), serde_json::to_vec(&pins).unwrap_or_default());
                self.pins = Some(pins);
            }
            UiAction::Back if self.drawer.is_some() => self.drawer = None,
            // Joy comes to the front: the All apps drawer and any menu give way to it.
            UiAction::ChatNew => {
                let _ = std::fs::remove_file(chat_path());
                self.chat_kept = None;
                self.chat = Some(Vec::new());
            }
            UiAction::OpenJoy => { self.drawer = None; self.menu = None; self.tile_menu = None; self.chat_mut(); }
            UiAction::Back => match &self.page {
                // Inside an app (an open note, a subfolder): back within it first.
                Some(Page::App { view }) if self.chat.is_none() && view.inner() => {
                    let app = view.app();
                    self.call(rt, app, "back", Value::Null);
                    self.app_page(rt, app, false);
                }
                _ => if self.chat.is_some() { self.chat_close() } else { self.page = None },
            },
            UiAction::Home => {
                (self.drawer, self.menu, self.tile_menu, self.key_menu, self.open_group) = (None, None, None, None, None);
                if self.chat.is_some() { self.chat_close() }
                self.page = None;
            }
            UiAction::AppCall { method, args } => {
                let (svc, m) = method.split_once('.').unwrap_or((method.as_str(), ""));
                // The Phone screen's ways into other screens: text someone, add a contact,
                // and Joy's permissions in the phone's Settings.
                match (svc, m) {
                    ("phone", "text") => {
                        self.act(rt, UiAction::Open { app: "messages".into() });
                        return self.act(rt, UiAction::AppCall { method: "messages.new".into(), args });
                    }
                    ("phone", "new") => {
                        self.act(rt, UiAction::Open { app: "contacts".into() });
                        return self.act(rt, UiAction::AppCall { method: "contacts.new".into(), args });
                    }
                    ("phone", "allow") => return self.act(rt, UiAction::PhoneSettings { page: "joy".into() }),
                    _ => {}
                }
                // Files: a document, sheet, deck or PDF opens in the phone's own app for it.
                if (svc, m) == ("files", "open") {
                    if let Some(app) = args["path"].as_str().and_then(app_for) {
                        match ok(rt.call(app, "open", json!({ "path": args["path"] }))) {
                            Ok(_) => return self.act(rt, UiAction::Open { app: app.to_string() }),
                            Err(e) => { self.toast = Some(e); return }
                        }
                    }
                }
                // A Done card's Open, getting a file from the PC: say plainly why it didn't come.
                if m == "fetch" {
                    if let Err(e) = ok(rt.call(svc, m, args.clone())) {
                        let (said, gone) = fetch_trouble(&e);
                        if gone {
                            let url = args["url"].as_str().unwrap_or("").to_string();
                            let base = joy::gateway_base();
                            let tasks = self.atom.get_or_insert_with(load_atom);
                            if let Some(t) = tasks.iter_mut().find(|t| t.made.iter().any(|mi| made_url(base.as_deref(), mi).as_deref() == Some(url.as_str()))) {
                                let old = done_line(t);
                                t.gone = true;
                                let new = done_line(t);
                                if let Some(chat) = self.chat.as_mut() { for l in chat.iter_mut() { if *l == old { *l = new.clone() } } }
                            }
                            let snapshot = tasks.clone();
                            save_atom(&snapshot);
                        }
                        self.say(said);
                        return;
                    }
                    // It came: the app shows it (the call above already saved and opened it).
                    if self.chat.is_some() { self.chat_close() }
                    return self.act(rt, UiAction::Open { app: svc.to_string() });
                }
                if let Some(v) = self.call(rt, svc, m, args) {
                    // A search result or store tile that leads somewhere else.
                    if let Some(text) = v["ask"].as_str() { self.page = None; return self.act(rt, UiAction::Ask { text: text.into(), here: None, quiet: false, aloud: false }) }
                    if let Some(app) = v["open"].as_str() {
                        // From Joy's chat (a Done card's Open): the app comes up in front.
                        if self.chat.is_some() { self.chat_close() }
                        return self.act(rt, UiAction::Open { app: app.into() });
                    }
                    if let Some(t) = v["toast"].as_str() { self.toast = Some(t.to_string()) }
                    if let Some(text) = v["share_out"].as_str() {
                        if let Some(p) = pine_hal::host::installed() {
                            if let Err(e) = p.call("intent.share", json!({ "text": text })) { self.toast = Some(format!("I couldn't open sharing. {e}")) }
                        } else { self.toast = Some(text.to_string()) }
                    }
                    if let Some(mail) = v.get("email_out").filter(|m| m.is_object()) {
                        let to = mail["to"].as_str().unwrap_or("");
                        match pine_hal::host::installed().map(|p| p.call("intent.email", mail.clone())) {
                            Some(Ok(_)) => {}
                            _ => self.toast = Some(format!("I couldn't open email. Please write to {to} and say which chat it is.")),
                        }
                    }
                    match (svc, m) {
                        ("phone", "dial") => return self.phone_page(rt, false),
                        ("sms", "send") => self.toast = Some(format!("Text sent to {}.", v["to"].as_str().unwrap_or("them"))),
                        _ => {}
                    }
                }
                if let Some(app) = self.open_app() { self.app_page(rt, app, false) }
                if matches!(self.page, Some(Page::Phone { .. })) { self.phone_page(rt, false) }
            }
            UiAction::Timed { .. } => {}
            UiAction::SpeedClear => crate::speed::clear(),
            UiAction::RestShow => self.rest_open = !self.rest_open,
            UiAction::RestSkip => {
                let keys: Vec<String> = self.phone_items.iter().filter(|n| !needs_you(n, note_kind(n))).map(|n| n.key.clone()).collect();
                let t = self.triage.get_or_insert_with(load_triage);
                for k in keys { t.entry(k).or_insert_with(|| "skip".into()); }
                save_triage(t);
                self.rest_open = false;
            }
            UiAction::Ahead { on } => { let _ = rt.call("first", "ahead", json!({ "on": on })); if !on { self.toast = Some("OK. You can turn it on later in Settings, under Joy goes first.".into()) } }
            UiAction::FirstQuiet { kind, quiet } => { let _ = rt.call("first", "quiet", json!({ "kind": kind, "quiet": quiet })); }
            UiAction::Ask { text, here, quiet, aloud } => {
                let was_open = self.chat.is_some();
                pine_agent::stream::begin(aloud);
                let asked_at = self.chat.as_ref().map_or(0, |c| c.len());
                self.ask(rt, text, here);
                // What Joy ended up saying, to tell whether her voice already has all of it.
                let said: Vec<String> = self.chat.as_ref().map(|c| c.iter().skip(asked_at).filter_map(|l| match l { Line::Joy(t) => Some(t.clone()), _ => None }).collect()).unwrap_or_default();
                let (timing, whole) = pine_agent::stream::end(if said.len() == 1 { &said[0] } else { "" });
                let quick = timing.steps.is_empty() || pine_agent::fallback::was_quick();
                crate::speed::record(&timing, aloud, quick);
                // The voice is told the answer is over, and whether it has said all of it already.
                if aloud { if let Some(p) = pine_hal::host::installed() { let _ = p.call("voice.part", json!({ "done": true, "whole": whole })); } }
                // Asked from the character: a plain answer is said on the home screen. A question
                // that needs a tap (Yes / Not now, a Done card) opens Joy as usual.
                if quiet && !was_open {
                    if let Some(Some(Line::Joy(said))) = self.chat.as_ref().map(|c| c.last().cloned()) {
                        self.chat_close();
                        self.toast = Some(said);
                    }
                }
            }
            // A friend's app or skill, after the owner's yes.
            UiAction::Confirm { yes } if self.offered.is_some() => {
                self.chat_mut().push(Line::You(if yes { "Yes" } else { "Not now" }.into()));
                let line = match (self.offered.take(), yes) {
                    (_, false) => "OK, I left it out.".to_string(),
                    (Some(Offer::App(m)), true) => match crate::made::save(&m) { Ok(()) => format!("\"{}\" is on your home screen.", m.name), Err(e) => format!("I couldn't add it. {e}") },
                    (Some(Offer::Skill(say, what)), true) => match ok(rt.call("routines", "add", json!({ "when": format!("when I say {say}"), "do": what, "name": say }))) {
                        Ok(_) => format!("Added. Say \"{say}\" and I'll do it."),
                        Err(e) => format!("I couldn't add it. {e}"),
                    },
                    (None, true) => String::new(),
                };
                self.chat_mut().push(Line::Joy(line));
            }
            UiAction::MadeChange { id, text } => {
                let said = if text.trim().is_empty() { "Type what to change first, like \"make the buttons bigger\".".to_string() } else { self.change_app(&id, text.trim()) };
                self.toast = Some(said);
            }
            UiAction::MadeUndo { id } => if let Some(mut m) = crate::made::get(&id) {
                self.toast = Some(match crate::made::undo(&mut m) { Ok(()) => "The last change is undone.".into(), Err(e) => e });
            },
            UiAction::MadeShare { id } => if let Some(m) = crate::made::get(&id) {
                let text = format!("I made an app with Joy: {}. To get it, copy this whole message and paste it into Joy.\n\n{}", m.name, crate::made::code(&m));
                self.share_out(&text, "The app's code is ready. What you typed into the app is not in it.");
            },
            UiAction::MadeRemove { id } => { crate::made::remove(&id); self.made_open = None; self.page = None; self.toast = Some("That app is removed.".into()); }
            UiAction::SkillShare { say, what } => {
                let text = format!("I taught Joy a skill: \"{say}\". To get it, copy this whole message and paste it into Joy.\n\n{}", crate::made::skill_code(&say, &what));
                self.share_out(&text, "The skill's code is ready.");
            }
            UiAction::Confirm { yes } => {
                self.chat_mut().push(Line::You(if yes { "Yes" } else { "Not now" }.into()));
                self.agent(rt, "confirm", json!({ "approve": yes }));
            }
            UiAction::Open { app } if app.starts_with("made-") => match crate::made::get(&app[5..]) {
                Some(m) => { self.made_open = Some(m.id); self.page = Some(Page::Soon { name: m.name }); }
                None => self.toast = Some("That app isn't on this phone any more.".into()),
            },
            UiAction::Open { app } => match app.as_str() {
                "create" => { self.chat_mut(); }
                "phone" => self.phone_page(rt, true),
                "messages" => self.app_page(rt, "messages", true),
                "settings" => {
                    let v = self.call(rt, "wifi", "scan", Value::Null).unwrap_or(Value::Null);
                    self.page = Some(Page::Settings { networks: serde_json::from_value::<Vec<Network>>(v).unwrap_or_default() });
                }
                "plan" if on_ios() => { self.toast = Some("Joy Wireless plans aren't on iPhone yet.".into()); }
                "plan" => self.plan_page(rt),
                app if pine_apps::is_app(app) => {
                    // The Joy Store lists the apps made on the owner's PC as they are now.
                    if app == "store" { if let Some(apps) = joy::apps() { self.call(rt, "store", "sync", json!({ "apps": apps })); } }
                    self.app_page(rt, app, true)
                }
                // The camera is the phone's own camera app.
                "camera" if pine_hal::host::installed().is_some() => {
                    if let Some(Err(e)) = pine_hal::host::installed().map(|p| p.call("intent.camera", Value::Null)) { self.toast = Some(e) }
                }
                other => self.page = Some(Page::Soon { name: app_label(other).into() }),
            },
            UiAction::Dial { number } => {
                // Dialled on the keypad, so that's where hanging up goes back to.
                self.call(rt, "phone", "tab", json!({ "tab": "keypad" }));
                if self.call(rt, "phone", "dial", json!({ "number": number })).is_some() { self.phone_page(rt, false) }
            }
            UiAction::Hangup => if self.call(rt, "phone", "hangup", Value::Null).is_some() { self.phone_page(rt, false) },
            UiAction::JoinWifi { ssid } => {
                self.call(rt, "wifi", "connect", json!({ "ssid": ssid }));
                if let Some(Page::Settings { .. }) = self.page { self.act(rt, UiAction::Open { app: "settings".into() }) }
            }
            UiAction::Dismiss { id } => match self.phone_items.iter().find(|n| note_id(&n.key) == id) {
                Some(n) => {
                    if let Some(p) = pine_hal::host::installed() { let _ = p.call("notifications.dismiss", json!({ "key": n.key })); }
                    self.dismissed.push((id, std::time::Instant::now()));
                }
                None => { self.call(rt, "notify", "dismiss", json!({ "id": id })); }
            },
            UiAction::NoteOpen { id, key } => {
                // One of the phone's own.
                if let Some(n) = self.phone_items.iter().find(|n| if key.is_empty() { note_id(&n.key) == id } else { n.key == key }).cloned() {
                    if let Err(e) = open_note(&n) { self.toast = Some(e) }
                    return;
                }
                // One of Joy's: it opens its app here, and is then read.
                let own = self.call(rt, "notify", "list", Value::Null).and_then(|l| l.as_array()?.iter().find(|n| n["id"] == id).cloned());
                let Some(n) = own else { self.toast = Some("That notification is gone already.".into()); return };
                self.call(rt, "notify", "dismiss", json!({ "id": id }));
                match n["app"].as_str().unwrap_or("") {
                    "Messages" => {
                        // The conversation with news from whoever the notification names.
                        let st = self.call(rt, "messages", "status", json!({})).unwrap_or(Value::Null);
                        let chat = st["news"].as_array().into_iter().flatten().filter(|c| c["title"] == n["title"])
                            .max_by_key(|c| (c["last"] == n["body"], c["at"].as_i64())).and_then(|c| c["id"].as_str());
                        self.act(rt, match chat { Some(id) => UiAction::OpenChat { id: id.into() }, None => UiAction::Open { app: "messages".into() } })
                    }
                    "Phone" => self.act(rt, UiAction::Open { app: "phone".into() }),
                    "Clock" => self.act(rt, UiAction::Open { app: "clock".into() }),
                    "Calendar" => {
                        self.act(rt, UiAction::Open { app: "calendar".into() });
                        // The event itself, if it is still there.
                        if ok(rt.call("calendar", "open", json!({ "title": n["title"] }))).is_ok() { self.app_page(rt, "calendar", false) }
                    }
                    joy_wireless::BRAND => self.act(rt, UiAction::Open { app: "plan".into() }),
                    _ => self.act(rt, UiAction::OpenJoy),
                }
            }
            UiAction::OpenChat { id } => {
                // Opening Messages starts at its list, so the conversation comes second.
                self.act(rt, UiAction::Open { app: "messages".into() });
                self.act(rt, UiAction::AppCall { method: "messages.open".into(), args: json!({ "id": id }) });
            }
            UiAction::Feedback => if let Some(p) = pine_hal::host::installed() {
                let info = p.call("app.info", Value::Null).unwrap_or(Value::Null);
                let mode = ok(rt.call("system", "info", Value::Null)).map(|i| i["ai"].as_str().unwrap_or("local").to_string()).unwrap_or_default();
                let (subject, body) = feedback_mail(&info, &mode);
                if let Err(e) = p.call("feedback.open", json!({ "to": FEEDBACK_TO, "subject": subject, "body": body })) { self.toast = Some(e) }
            },
            UiAction::PhoneSettings { page } => if let Some(p) = pine_hal::host::installed() {
                if let Err(e) = p.call("settings.open", json!({ "page": page })) { self.toast = Some(e) }
            },
            UiAction::JoyUndo { id } => match ok(rt.call("activity", "undo", json!({ "id": id }))) {
                Ok(_) => self.toast = Some("Undone.".into()),
                Err(e) => self.toast = Some(e),
            },
            UiAction::MemoryForget { id } => match ok(rt.call("memory", "forget", json!({ "id": id }))) {
                Ok(_) => self.toast = Some("Forgotten.".into()),
                Err(e) => self.toast = Some(e),
            },
            UiAction::RoutineRemove { id } => if let Err(e) = ok(rt.call("routines", "remove", json!({ "id": id }))) { self.toast = Some(e) },
            UiAction::RoutinePause { id, on } => if let Err(e) = ok(rt.call("routines", "pause", json!({ "id": id, "on": on }))) { self.toast = Some(e) },
            UiAction::HandsForbid { app } => match ok(rt.call("hands", "forbid", json!({ "app": app }))) {
                Ok(_) => self.toast = Some("Joy won't use that app any more.".into()),
                Err(e) => self.toast = Some(e),
            },
            UiAction::HandsSetup => if let Err(e) = ok(rt.call("hands", "setup", json!({}))) { self.toast = Some(e) },
            UiAction::AutopilotOn { until, name, note } => match ok(rt.call("autopilot", "on", json!({ "until": until, "name": name, "note": note }))) {
                Ok(_) => self.toast = Some("Autopilot is on. Joy answers for you.".into()),
                Err(e) => self.toast = Some(e),
            },
            UiAction::AutopilotOff => match ok(rt.call("autopilot", "off", json!({}))) {
                Ok(r) => self.toast = Some(format!("Autopilot is off. {}", r["report"].as_str().unwrap_or(""))),
                Err(e) => self.toast = Some(e),
            },
            UiAction::AutopilotSet { set } => if let Err(e) = ok(rt.call("autopilot", "set", set)) { self.toast = Some(e) },
            UiAction::AutopilotVoice { on, set } => match ok(rt.call("autopilot", "set", set)).and_then(|_| ok(rt.call("autopilot", "voice", json!({ "on": on })))) {
                Ok(_) => self.toast = Some(if on { "One more step: send the calls Joy declines to her number." } else { "Joy texts callers instead." }.into()),
                Err(e) => self.toast = Some(e),
            },
            UiAction::AutopilotForward { on, set } => if let Err(e) = ok(rt.call("autopilot", "set", set)).and_then(|_| ok(rt.call("autopilot", "forward", json!({ "on": on })))) { self.toast = Some(e) },
            UiAction::QuickPhone { on } => {
                let off = quick_off_flag();
                if on { let _ = std::fs::remove_file(&off); } else { let _ = std::fs::write(&off, b"1"); }
                pine_agent::fallback::set_quick(on);
            }
            UiAction::StayLinked { on } => if let Some(p) = pine_hal::host::installed() {
                if let Err(e) = p.call("link.stay", json!({ "on": on })) { self.toast = Some(e) }
            },
            UiAction::PhoneAi { op } => if let Some(p) = pine_hal::host::installed() {
                // Removing the phone's AI lets go of its pinned hash too, so a fresh download starts clean.
                if op == "remove" || op == "remove_mini" {
                    let key = if op == "remove" { "path" } else { "mini_path" };
                    let path = p.call("ai.local", json!({ "op": "status" })).ok().and_then(|s| s[key].as_str().map(String::from));
                    if let (Some(h), Some(path)) = (pine_receipts::weights::global(), path) { let _ = h.forget(std::path::Path::new(&path)); }
                }
                if let Err(e) = p.call("ai.local", json!({ "op": op })) { self.toast = Some(e) }
            },
            UiAction::NotifAccess => if let Some(p) = pine_hal::host::installed() {
                if let Err(e) = p.call("notifications.access", Value::Null) { self.toast = Some(e) }
            },
            UiAction::Activate { plan } => if let Some(v) = self.call(rt, "carrier", "activate", json!({ "plan": plan })) {
                self.plan_page(rt);
                if let Some(e) = v["profile"]["error"].as_str() {
                    self.toast = Some(format!("Service is on, but mobile data isn't set up yet: {e}"));
                }
            },
            UiAction::SetupCarrier => if let Some(v) = self.call(rt, "carrier", "setup", Value::Null) {
                self.toast = Some(if v["restart_needed"] == true {
                    "Mobile data and VoLTE settings applied. Restart the phone to finish.".into()
                } else { "Mobile data and VoLTE settings applied.".into() });
            },
            UiAction::JoyConnect { url, key, model } => {
                self.joy_found.clear();
                self.joy_note = Some(match rt.joy_connect(&url, &key, model.as_deref()) {
                    Ok(cfg) => { self.chat_close(); format!("Connected. {} answers on this phone now.", joy::model_label(&cfg.model)) }
                    Err(e) => e,
                });
            }
            UiAction::JoyFind => {
                self.joy_found = joy::find();
                self.joy_note = Some(match self.joy_found.len() {
                    0 => "No JoyCreate found on this Wi-Fi. In JoyCreate, turn on API Gateway and open it to the local network. Away from home, type your PC's Tailscale address or tunnel link.".into(),
                    1 => "Found JoyCreate. Add your gateway key and tap Connect.".into(),
                    n => format!("Found {n} PCs running JoyCreate. Pick one."),
                });
            }
            UiAction::JoyScan => {
                self.joy_note = Some(match pine_hal::host::installed().map(|p| p.call("scan.open", json!({ "for": "pair" }))) {
                    Some(Ok(_)) => "Point the camera at the QR code in JoyCreate (Connect your phone).".into(),
                    Some(Err(e)) => e,
                    None => "Scanning works on the phone.".into(),
                });
            }
            UiAction::JoyForget { kind } => {
                let g = crate::joy_lock();
                let mut cfg = joy::JoyConfig::load();
                let gone: Vec<joy::Place> = cfg.places.iter().filter(|p| p.kind == kind).cloned().collect();
                cfg.places.retain(|p| p.kind != kind);
                let was_used = gone.iter().any(|p| p.urls.contains(&cfg.url));
                self.joy_note = Some(if !was_used {
                    let _ = cfg.save();
                    "Forgotten.".into()
                } else if cfg.places.is_empty() {
                    drop(g);
                    rt.joy_off();
                    self.chat_close();
                    "Forgotten. Joy is back on the offline assistant.".into()
                } else {
                    // Move to what is left: the first that answers, with what its key may use.
                    let cands = cfg.candidates();
                    let reached = cands.iter().find_map(|(u, k)| joy::check(u, k).ok().map(|m| (u.clone(), k.clone(), m)));
                    let (url, key, models) = match reached {
                        Some(r) => r,
                        None => { let (u, k) = cands.into_iter().next().unwrap_or_default(); (u, k, Vec::new()) }
                    };
                    cfg.model = joy::pick_model(&cfg.model, &models);
                    cfg.url = url;
                    cfg.key = key;
                    cfg.models = models;
                    let _ = cfg.save();
                    rt.restart_agent(&cfg);
                    let label = cfg.current_place().map(|p| p.label()).unwrap_or_else(|| cfg.places[0].label());
                    format!("Forgotten. Joy uses {label} now.")
                });
            }
            UiAction::JoyOff => {
                rt.joy_off();
                self.joy_found.clear();
                self.chat_close();
                self.joy_note = Some("Joy is back on the offline assistant.".into());
            }
        }
    }

    pub fn state(&mut self, rt: &Runtime) -> ShellState {
        let mut s = ShellState { ai: "local".into(), ..Default::default() };
        let mut carrier_open = false;
        if let Ok(i) = ok(rt.call("system", "info", Value::Null)) {
            s.ai = i["ai"].as_str().unwrap_or("local").into();
            s.hardware = i["hardware"].as_str().unwrap_or("").into();
            carrier_open = i["carrier_open"] == true;
        }
        s.ai_online = !s.ai.starts_with("local");
        // "Joy Wireless" only once it is open; until then the phone is on its own carrier.
        s.carrier = (s.hardware == "sim" || carrier_open).then(|| if s.hardware == "sim" { "Simulated".into() } else { "Joy Wireless".into() });
        if let Ok(b) = ok(rt.call("power", "battery", Value::Null)) {
            s.battery = b["percent"].as_u64().unwrap_or(0).min(100) as u8;
            s.charging = b["charging"] == true;
        }
        if let Ok(w) = ok(rt.call("wifi", "current", Value::Null)) { s.wifi = w["connected"].as_str().map(String::from) }
        if let Ok(n) = ok(rt.call("notify", "list", Value::Null)) {
            s.notes = n.as_array().into_iter().flatten().map(|n| Note {
                id: n["id"].as_u64().unwrap_or(0),
                app: n["app"].as_str().unwrap_or("").into(),
                title: n["title"].as_str().unwrap_or("").into(),
                body: n["body"].as_str().unwrap_or("").into(),
                when: String::new(),
            }).collect();
        }
        if let Ok(g) = ok(rt.call("apps", "glance", Value::Null)) { s.glance = serde_json::from_value(g).unwrap_or_default() }
        if let Ok(t) = ok(rt.call("store", "tiles", Value::Null)) { s.tiles = serde_json::from_value(t).unwrap_or_default() }
        // Keep an open app current (timers count down, alarms switch off).
        if let Some(app) = self.open_app() {
            if let Ok(view) = ok(rt.call(app, "view", Value::Null)) { if let Some(view) = View::from_bus(&view) { self.page = Some(Page::App { view }) } }
        }
        s.call = ok(rt.call("phone", "now", Value::Null)).ok().and_then(|v| serde_json::from_value(v).ok()).flatten();
        // The same for Phone: a call that just ended joins Recents, and End goes away.
        if matches!(self.page, Some(Page::Phone { .. })) {
            if let Some(view) = ok(rt.call("phone", "book", Value::Null)).ok().and_then(|v| serde_json::from_value(v).ok()) { self.page = Some(Page::Phone { view }) }
        }
        // The shell shows the first three; remember their ids for Dismiss.
        // The phone's own notifications come first, newest on top (when the owner allowed it).
        self.phone_notes = None;
        self.phone_items.clear();
        if let Some((on, items)) = phone_notifications() {
            self.phone_notes = Some(on);
            self.phone_items = items.clone();
            // Android takes a moment to clear one: until then, don't bring its card back.
            self.dismissed.retain(|(_, at)| at.elapsed().as_millis() < 2500);
            for (i, n) in items.into_iter().filter(|n| !self.dismissed.iter().any(|(id, _)| *id == note_id(&n.key))).enumerate() {
                s.notes.insert(i, Note { id: note_id(&n.key), app: n.app, title: n.title, body: n.text, when: String::new() });
            }
        }
        self.heard_tick(rt);
        s.page = self.page.clone();
        s.chat = self.chat.clone();
        s.toast = self.toast.clone();
        self.toast_seen = self.toast.is_some();
        s
    }

    /// The screen as HTML (the inside of `#pine-root`).
    pub fn render(&mut self, rt: &Runtime) -> String {
        self.atom_tick();
        self.routine_news(rt);
        self.weather_tick(rt);
        let state = self.state(rt);
        let settings = matches!(state.page, Some(Page::Settings { .. }));
        if !settings { self.joy_note = None; self.joy_found.clear() }
        let home = state.page.is_none() && state.chat.is_none();
        let grid = state.page.is_none();
        let notes = state.notes.len();
        self.store_tiles = state.tiles.clone();
        let mut html = render_html(state);
        // The home screen is for apps: one notification shows there, the rest wait on the rundown.
        if home && notes > 1 {
            const APPS: &str = "<div class=\"p-apps";
            if let Some(i) = html.find(APPS) {
                html.insert_str(i, &format!("<button class=\"pm-morenotes\">+{} more on your rundown</button>", notes - 1));
            }
        }
        // An earlier conversation is still here: offer a clean start above it.
        if self.chat.as_ref().is_some_and(|c| !c.is_empty()) {
            const CHAT: &str = "<div class=\"p-chat\"";
            if let Some(i) = html.find(CHAT).and_then(|i| html[i..].find('>').map(|j| i + j + 1)) {
                html.insert_str(i, &format!("<button class=\"pm-newchat\" data-send=\"{}\">Start a new chat</button>", esc(&json!({ "type": "chat_new" }).to_string())));
            }
        }
        if home && self.drawer.is_none() {
            // A handle above the dock: tap it or swipe up for every app on the phone.
            const DOCK: &str = "<nav class=\"p-dock";
            if let Some(i) = html.find(DOCK) { html.insert_str(i, "<button class=\"pm-all\" aria-label=\"All apps\"><i></i>All apps</button>") }
            // The phone's apps the owner keeps on the home screen sit with PineOS's own.
            // Craft apps the owner put on the home screen.
            let added: String = self.home.get_or_insert_with(crate::home::Home::load).added.iter()
                .filter_map(|k| k.strip_prefix("app:")).filter_map(|id| pine_shell::SUITE.iter().find(|a| a.0 == id))
                .map(|(id, label, path)| format!("<button class=\"p-app\" data-app=\"{id}\"><i><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{path}\"/></svg></i><span>{label}</span></button>")).collect();
            if !added.is_empty() {
                const END: &str = "</div><button class=\"pm-all\"";
                if let Some(i) = html.find(END) { html.insert_str(i, &added) }
            }
            // Apps the owner made by asking Joy.
            let made: String = crate::made::list().iter().map(|m| format!("<button class=\"p-app pm-madeapp\" data-app=\"made-{}\"><i>{}</i><span>{}</span></button>",
                esc(&m.id), esc(&m.name.chars().next().unwrap_or('A').to_uppercase().to_string()), esc(&m.name))).collect();
            if !made.is_empty() {
                const END: &str = "</div><button class=\"pm-all\"";
                if let Some(i) = html.find(END) { html.insert_str(i, &made) }
            }
            let pins = self.pins.get_or_insert_with(load_pins);
            if !pins.is_empty() {
                let tiles: String = pins.iter().map(|(name, package)| format!(
                    "<button class=\"p-app pm-pin\" data-pkg=\"{}\"><i data-icon=\"{}\">{}</i><span>{}</span></button>",
                    esc(package), esc(package), esc(&name.chars().next().unwrap_or('?').to_uppercase().to_string()), esc(name))).collect();
                const END: &str = "</div><button class=\"pm-all\"";
                if let Some(i) = html.find(END) { html.insert_str(i, &tiles) }
            }
        }
        if let Some(apps) = &self.drawer {
            let mut d = String::from("<div class=\"pm-drawer\"><div class=\"pm-dhead\"><button class=\"pm-dclose\" aria-label=\"Close apps\">&#8249;</button>\
                <input id=\"pm-appsearch\" type=\"search\" placeholder=\"Search your apps\" autocomplete=\"off\"></div><div class=\"pm-dgrid\">");
            // PineOS's own apps come first: the everyday ones, the office (Craft) apps, then Joy Store apps.
            // Press and hold any of them to put it on or take it off the home screen.
            for (id, label, path) in pine_shell::home_apps() {
                d.push_str(&format!("<button class=\"pm-sapp pm-home-app\" data-app=\"{id}\" data-key=\"app:{id}\" data-name=\"{}\"><i class=\"pm-sicon\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{path}\"/></svg></i><span>{label}</span></button>", label.to_lowercase()));
            }
            for t in &self.store_tiles {
                d.push_str(&format!("<button class=\"pm-sapp pm-web-app\" data-key=\"web:{}\" data-call=\"store.launch\" data-args=\"{}\" data-name=\"{}\"><i class=\"pm-wicon\" style=\"--h: {}\" data-icon=\"{}\" data-site=\"{}\">{}</i><span>{}</span></button>",
                    esc(&t.id), esc(&json!({ "id": t.id }).to_string()), esc(&t.name.to_lowercase()), t.hue, esc(&t.package), esc(&t.site), esc(&t.letter), esc(&t.name)));
            }
            for (id, label, path) in pine_shell::SUITE {
                d.push_str(&format!("<button class=\"pm-sapp\" data-app=\"{id}\" data-key=\"app:{id}\" data-name=\"{} {}\"><i class=\"pm-sicon\"><svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{path}\"/></svg></i><span>{label}</span></button>", label.to_lowercase(), match *id { "writer" => "word document docx doc office letter", "sheets" => "excel spreadsheet xlsx csv table budget office", "pdf" => "pdf acrobat reader document office", "slides" => "powerpoint pptx presentation deck office", "photo" => "photo picture image edit crop gallery", "vector" => "svg drawing draw logo icon illustration", "layout" => "page layout flyer poster brochure designcraft publisher", _ => "office" }));
            }
            for (name, package) in apps {
                let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                d.push_str(&format!("<button class=\"pm-aapp\" data-pkg=\"{}\" data-name=\"{}\"><i data-icon=\"{}\">{}</i><span>{}</span></button>",
                    esc(package), esc(&name.to_lowercase()), esc(package), esc(&letter), esc(name)));
            }
            if apps.is_empty() { d.push_str("<p class=\"pm-none\">No other apps on this phone yet.</p>") }
            else { d.push_str("<p class=\"pm-dtip\">Press and hold an app to put it on your home screen.</p>") }
            d.push_str("</div><p class=\"pm-none pm-nomatch\" hidden>That app isn't on this phone yet.</p>\
                <button class=\"pm-getapp p-glass\">Get more apps from the store</button></div>");
            html.push_str(&d);
        }
        if grid {
            let today = self.rundown(rt);
            html.push_str(&today);
            let layout = serde_json::to_string(self.home.get_or_insert_with(crate::home::Home::load)).unwrap_or_default();
            let cue = self.cue.as_ref().map(|c| c.to_string()).unwrap_or_default();
            // Which apps have news (counts only: no titles or words leave the rundown), and
            // how many ATOM jobs the PC is working on, for Joy Space's paper planes and PC line.
            let mut news = serde_json::Map::new();
            for n in &self.phone_items {
                let key = if n.package.is_empty() { "_other".to_string() } else { format!("pkg:{}", n.package) };
                let c = news.get(&key).and_then(|v| v.as_u64()).unwrap_or(0);
                news.insert(key, json!(c + 1));
            }
            let busy = self.atom.as_ref().map_or(0, |t| t.iter().filter(|t| t.status == "running" || t.status == "queued").count());
            html.push_str(&format!("<div id=\"pm-home\" hidden data-layout=\"{}\" data-open=\"{}\" data-cue=\"{}\" data-news=\"{}\" data-atom=\"{busy}\" data-visit=\"{}\"></div>",
                esc(&layout), esc(self.open_group.as_deref().unwrap_or("")), esc(&cue), esc(&Value::Object(news).to_string()), esc(self.visit.as_deref().unwrap_or(""))));
        }
        // A job ATOM finished while Joy was closed: a note over everything (the drawer too)
        // until Joy is opened, where its Done card waits.
        if self.chat.is_none() {
            if let Some(t) = self.atom.iter().flatten().find(|t| finished(&t.status) && !t.told) {
                let what = short(&t.request, 50);
                let said = if t.status == "done" { format!("ATOM finished: {what}") } else { format!("ATOM couldn't finish: {what}") };
                html.push_str(&format!("<button class=\"pm-atomnote p-glass {}\" data-send=\"{}\"><b>{}</b><span>Tap to see it in Joy</span></button>",
                    if t.status == "done" { "done" } else { "failed" }, esc(&json!({ "type": "open_joy" }).to_string()), esc(&said)));
            }
        }
        if let Some((key, name)) = self.tile_menu.clone() {
            html.push_str(&self.tile_sheet(&key, &name));
        }
        if let Some((key, name)) = self.key_menu.clone() {
            html.push_str(&self.key_sheet(&key, &name));
        }
        if let Some((name, package)) = &self.menu {
            let pinned = self.pins.iter().flatten().any(|(_, p)| p == package);
            html.push_str(&format!("<div class=\"pm-menu\"><button class=\"pm-mscrim\" aria-label=\"Close\"></button><div class=\"pm-msheet p-glass\"><b>{}</b>\
                <button class=\"pm-mopen primary\" data-pkg=\"{p}\">Open</button><button class=\"pm-mpin\" data-pkg=\"{p}\">{}</button><button class=\"pm-mcancel\">Cancel</button></div></div>",
                esc(name), if pinned { "Remove from home screen" } else { "Add to home screen" }, p = esc(package)));
        }
        // An app the owner made: its page, closed off in a frame, with a box to change it by asking.
        if !matches!(self.page, Some(Page::Soon { .. })) { self.made_open = None }
        if let Some(m) = self.made_open.as_deref().and_then(crate::made::get) {
            const EMPTY: &str = "<p class=\"p-empty\">";
            if let Some((i, j)) = html.find(EMPTY).and_then(|i| Some((i, i + html[i..].find("</p>")? + 4))) {
                let act = |label: &str, a: Value| send(label, a, "");
                let app = format!("<div class=\"pm-made\" data-made=\"{id}\"><iframe class=\"pm-mframe\" title=\"{name}\" sandbox=\"allow-scripts allow-forms\" srcdoc=\"{doc}\"></iframe>\
                    <div class=\"pm-mbar\"><input id=\"pm-mchange\" type=\"text\" placeholder=\"Tell Joy what to change\" autocomplete=\"off\"><button class=\"pm-send primary\" data-from=\"pm-mchange\" data-send=\"{change}\">Change</button></div>\
                    <div class=\"pm-tacts\">{undo}{share}{remove}</div>{friend}</div>",
                    id = esc(&m.id), name = esc(&m.name), doc = esc(&crate::made::frame(&m)),
                    change = esc(&json!({ "type": "made_change", "id": m.id }).to_string()),
                    undo = if m.prev.is_some() { act("Undo last change", json!({ "type": "made_undo", "id": m.id })) } else { String::new() },
                    share = act("Send to a friend", json!({ "type": "made_share", "id": m.id })),
                    remove = act("Remove this app", json!({ "type": "made_remove", "id": m.id })),
                    friend = if m.friend { "<p class=\"pm-hint\">A friend made this app. It can't reach the internet or anything else on your phone.</p>" } else { "" });
                html.replace_range(i..j, &app);
            }
        }
        if settings {
            // The shared shell has no Joy settings; add ours at the top of the page.
            const BODY: &str = "<div class=\"p-page-body\">";
            if let Some(i) = html.find(BODY) { html.insert_str(i + BODY.len(), &(autopilot_panel(rt) + &self.joy_panel() + &activity_panel(rt) + &receipts_panel(rt) + &memory_panel(rt) + &routines_panel(rt) + &hands_panel(rt) + &thinks_panel() + &first_panel(rt) + &speed_panel() + &link_panel() + &phone_ai_panel() + &phone_settings_panel() + &about_panel() + &self.notif_panel())) }
        }
        html
    }

    /// "Phone notifications" in Settings (Android): whether PineOS may show them, and the switch.
    fn notif_panel(&self) -> String {
        let Some(on) = self.phone_notes else { return String::new() };
        format!("<div class=\"pm-form p-glass pm-notif\"><b>Phone notifications</b>\
            <p class=\"pm-hint\">{}</p><button class=\"pm-notif-btn{}\">{}</button></div>",
            if on { "On. Your phone's notifications show on the home screen, and you can ask Joy \"what did I miss?\". They stay on the phone." }
            else { "Off. Turn this on to see your phone's notifications on the home screen and ask Joy \"what did I miss?\". They stay on the phone." },
            if on { "" } else { " primary" },
            if on { "Change in Android settings" } else { "Turn on" })
    }

    /// "Joy · World AI" in Settings: pairing by QR code first (PC, cloud or
    /// both), then the old by-hand form (address, key, who answers).
    fn joy_panel(&self) -> String {
        let cfg = joy::JoyConfig::load();
        let using = cfg.current_place().map(|p| p.label());
        let status = match (&using, cfg.connected()) {
            (Some(p), _) => format!("Connected to {p} · {}", joy::model_label(&cfg.model)),
            (None, true) => format!("Connected · {}", joy::model_label(&cfg.model)),
            _ => "Offline assistant".into(),
        };
        let url = match (self.joy_found.as_slice(), cfg.connected()) {
            ([one], _) => one.clone(),
            _ => cfg.url.clone(),
        };
        let mut h = format!(
            "<h4>Joy · World AI</h4>\
             <div class=\"p-row p-glass\"><b>Joy</b><span id=\"pm-status\">{}</span></div>\
             <div class=\"pm-form p-glass pm-pair\"><b>Sync with JoyCreate</b>\
             <p class=\"pm-hint\">In JoyCreate on your PC or your cloud workspace, open <b>Connect your phone</b>. Then tap Scan and point the camera at the code. \
             That's all: Joy, Messages, contacts and calendar sync with it. Scan both to use your PC at home and the cloud everywhere else.</p>",
            esc(&status));
        for p in &cfg.places {
            let on = p.urls.contains(&cfg.url);
            h.push_str(&format!(
                "<div class=\"pm-place\"><span>{} {}</span><small>{}</small><button class=\"pm-forget\" data-kind=\"{}\">Forget</button></div>",
                if p.kind == "cloud" { "☁️" } else { "💻" }, esc(&p.label()),
                if on { "In use" } else if p.kind == "cloud" { "Ready when your PC is out of reach" } else { "Ready" },
                esc(&p.kind)));
        }
        if let Some(n) = &self.joy_note { h.push_str(&format!("<p class=\"pm-note\">{}</p>", esc(n))) }
        h.push_str(&format!("<div class=\"pm-btns\"><button class=\"primary pm-scan\">📷 {}</button></div></div>",
            if cfg.places.is_empty() { "Scan the code" } else { "Scan another code" }));

        // By hand: the address and key typed in (and who answers).
        let open = (cfg.connected() && cfg.places.is_empty()) || !self.joy_found.is_empty();
        h.push_str(&format!(
            "<details class=\"pm-hand\"{}><summary>Connect by hand</summary><div class=\"pm-form p-glass\">\
             <label>JoyCreate on your PC<input id=\"joy-url\" inputmode=\"url\" autocapitalize=\"off\" autocorrect=\"off\" spellcheck=\"false\" placeholder=\"192.168.1.20 or your tunnel link\" value=\"{}\"></label>\
             <label>Gateway key<input id=\"joy-key\" type=\"password\" autocomplete=\"off\" placeholder=\"{}\"></label>",
            if open { " open" } else { "" }, esc(&url), if cfg.key.is_empty() { "Paste the key from JoyCreate" } else { "Saved. Paste a new key to change it" }));
        if cfg.connected() && !cfg.models.is_empty() {
            h.push_str("<label>Who answers<select id=\"joy-model\">");
            for m in &cfg.models {
                h.push_str(&format!("<option value=\"{}\"{}>{}</option>", esc(m), if *m == cfg.model { " selected" } else { "" }, esc(&joy::model_label(m))));
            }
            h.push_str("</select></label>");
        }
        // JoyCreate reached through the internet (the Cloudflare tunnel to the PC): works on Wi-Fi or cell data.
        if !cfg.url.contains(JOY_CLOUD) {
            h.push_str(&format!("<button class=\"pm-pc\" data-url=\"https://{JOY_CLOUD}/v1\">☁️ JoyCreate Cloud · {JOY_CLOUD}</button>"));
        }
        if self.joy_found.len() > 1 {
            for f in &self.joy_found { h.push_str(&format!("<button class=\"pm-pc\" data-url=\"{0}\">{0}</button>", esc(f))) }
        }
        h.push_str("<div class=\"pm-btns\"><button class=\"pm-find\">Find my PC</button>");
        if cfg.connected() { h.push_str("<button class=\"pm-off\">Turn off</button>") }
        h.push_str(&format!("<button class=\"primary pm-connect\">{}</button></div>", if cfg.connected() { "Update" } else { "Connect" }));
        h.push_str("<small>In JoyCreate on your PC: turn on API Gateway and make a key. At home, open the gateway to the local network and tap Find my PC. \
                    Anywhere, on Wi-Fi or cell data: type your tunnel link, then add the key. \
                    Your PC does the thinking: chats go from this phone to your PC only, and your PC is what takes part in World AI.</small></div></details>");
        h
    }
}

/// JoyCreate on the owner's PC, reached from anywhere through its Cloudflare tunnel.
pub const JOY_CLOUD: &str = "joy.joymarketplace.io";

/// True on iPhone (the Swift app installs a platform named "ios").
pub fn on_ios() -> bool { pine_hal::host::installed().is_some_and(|p| p.name() == "ios") }

/// The phone's own settings screens PineOS Settings opens (Android): id, button label.
pub const PHONE_SETTINGS: &[(&str, &str)] = &[
    ("display", "☀️ Display & brightness"), ("sound", "🔔 Sounds & volume"),
    ("bluetooth", "🎧 Bluetooth"), ("mobile", "📶 Mobile network"),
    ("battery", "🔋 Battery"), ("location", "📍 Location"),
    ("dnd", "🌙 Do not disturb"), ("language", "🌐 Language & keyboard"),
    ("accessibility", "👁️ Accessibility"), ("security", "🔒 Lock screen & security"),
    ("defaults", "🏠 Default apps"), ("apps", "📱 Apps"),
    ("storage", "💾 Storage"), ("about", "ℹ️ About phone"),
];

/// "What Joy did" in Settings: Joy's latest actions on the phone, newest first, each with Undo
/// where it can be taken back (`activity.list` / `activity.undo`, kept by the system service).
fn activity_panel(rt: &Runtime) -> String {
    let list = ok(rt.call("activity", "list", json!({ "limit": 12 }))).unwrap_or(Value::Null);
    let items = list.as_array().cloned().unwrap_or_default();
    let mut h = String::from("<div class=\"pm-form p-glass pm-activity\"><b>What Joy did</b>");
    if items.is_empty() {
        h.push_str("<p class=\"pm-hint\">Nothing yet. When Joy does something for you (a note, an alarm, a text), it shows here, with Undo where it can be taken back.</p>");
    }
    let now = pine_apps::store::now_ms();
    for e in &items {
        let mins = (now - e["at"].as_i64().unwrap_or(now)).max(0) / 60_000;
        let when = match mins { 0 => "just now".to_string(), 1..=59 => format!("{mins} min ago"), 60..=1439 => format!("{} h ago", mins / 60), _ => format!("{} d ago", mins / 1440) };
        let undo = if e["can_undo"] == true {
            format!("<button data-send=\"{}\">Undo</button>", esc(&json!({ "type": "joy_undo", "id": e["id"] }).to_string()))
        } else if e["undone"] == true { "<small>Undone</small>".to_string() } else { String::new() };
        h.push_str(&format!("<div class=\"pm-place\"><span>{}</span><small>{}</small>{undo}</div>", esc(e["what"].as_str().unwrap_or("")), esc(&when)));
    }
    h.push_str("</div>");
    h
}

/// "Receipts" in Settings: every AI call Joy makes (through the PC, or the phone's own AI and
/// voice) gets a signed, content-addressed receipt, stamped on Bitcoin hourly for free
/// (`receipts.status` / `receipts.list`, kept by pine-receipts). Fingerprints only, never words.
fn receipts_panel(rt: &Runtime) -> String {
    let st = ok(rt.call("receipts", "status", json!({}))).unwrap_or(Value::Null);
    if st["on"] != true { return String::new() }
    let n = |k: &str| st[k].as_u64().unwrap_or(0);
    let mut h = format!("<div class=\"pm-form p-glass pm-receipts\"><b>Receipts</b><p class=\"pm-hint\">{}</p>", esc(&format!(
        "Every answer Joy's AI gives, from your PC or this phone, gets a signed receipt: which model, when, and a fingerprint of the question and answer, never the words. \
         {} kept · {} stamped on Bitcoin · {} confirmed. Stamps are free and hourly; only a 32-byte fingerprint leaves the phone.",
        n("kept"), n("stamped"), n("bitcoin"))));
    let list = ok(rt.call("receipts", "list", json!({ "limit": 3 }))).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let now = pine_apps::store::now_ms();
    for k in &list {
        let r = &k["receipt"];
        let mins = (now - r["ts"].as_i64().unwrap_or(now)).max(0) / 60_000;
        let when = match mins { 0 => "just now".to_string(), 1..=59 => format!("{mins} min ago"), 60..=1439 => format!("{} h ago", mins / 60), _ => format!("{} d ago", mins / 1440) };
        let place = if r["run"]["device"] == "phone" { "on this phone" } else { "through your PC" };
        let cid = k["cid"].as_str().unwrap_or("");
        let short: String = cid.chars().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
        h.push_str(&format!("<div class=\"pm-place\"><span>{} {place}<br><small>…{}</small></span><small>{}</small></div>",
            esc(r["model"]["id"].as_str().unwrap_or("")), esc(&short), esc(&when)));
    }
    h.push_str("</div>");
    h
}

fn send(label: &str, action: Value, cls: &str) -> String {
    format!("<button class=\"{cls}\" data-send=\"{}\">{}</button>", esc(&action.to_string()), esc(label))
}

/// "What Joy remembers" in Settings: everything Joy keeps about the owner, people and places
/// (on this phone only), each with Forget. Joy learns them when told ("remember that…").
fn memory_panel(rt: &Runtime) -> String {
    let items = ok(rt.call("memory", "list", json!({}))).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let mut h = String::from("<div class=\"pm-form p-glass pm-memory\"><b>What Joy remembers</b>");
    if items.is_empty() {
        h.push_str("<p class=\"pm-hint\">Nothing yet. Tell Joy things to keep, like \"remember Mom's birthday is May 3\" or, at home, \"remember this place as home\". It stays on this phone.</p>");
    } else {
        h.push_str("<p class=\"pm-hint\">Kept on this phone only. Joy uses it when it helps; tap Forget to take anything away.</p>");
    }
    for f in items.iter().take(40) {
        let who = match f["kind"].as_str() { Some("me") => "You".to_string(), _ => f["name"].as_str().unwrap_or("").to_string() };
        h.push_str(&format!("<div class=\"pm-place\"><span><b>{}</b> {}</span>{}</div>", esc(&who), esc(f["fact"].as_str().unwrap_or("")),
            send("Forget", json!({ "type": "memory_forget", "id": f["id"] }), "")));
    }
    h.push_str("</div>");
    h
}

/// "Routines and skills" in Settings: what Joy does on her own (at a time, at a place, when
/// someone texts) and the words the owner taught her, each with Pause and Delete.
fn routines_panel(rt: &Runtime) -> String {
    let items = ok(rt.call("routines", "list", json!({}))).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let mut h = String::from("<div class=\"pm-form p-glass pm-routines\"><b>Routines and skills</b>");
    if items.is_empty() {
        h.push_str("<p class=\"pm-hint\">Ask Joy to do things on her own, like \"every weekday at 7am give me my morning brief\", \"when I get home, text Sam I'm back\" or \"when I say heading home, text Mom I'm on my way and start directions home\". Anything that sends, calls or pays still asks you first.</p>");
    }
    for r in &items {
        let id = r["id"].as_u64().unwrap_or(0);
        let on = r["on"] == true;
        let next = r["next"].as_str().map(|n| format!(" · next {n}")).unwrap_or_default();
        let kind = if r["skill"] == true { "Skill" } else { "Routine" };
        h.push_str(&format!("<div class=\"pm-place\"><span><b>{}</b> {kind}, {}{next}{}<br><small>{}</small></span>{}{}</div>",
            esc(r["name"].as_str().unwrap_or("")), esc(r["when"].as_str().unwrap_or("")), if on { "" } else { " · paused" },
            esc(r["do"].as_str().unwrap_or("")),
            send(if on { "Pause" } else { "Turn on" }, json!({ "type": "routine_pause", "id": id, "on": !on }), ""),
            // A skill can go to a friend who has Joy: its words and what it does, nothing else.
            r["when"].as_str().filter(|_| r["skill"] == true).and_then(|w| w.split('"').nth(1))
                .map(|say| send("Send to a friend", json!({ "type": "skill_share", "say": say, "what": r["do"] }), "")).unwrap_or_default()
                + &send("Delete", json!({ "type": "routine_remove", "id": id }), "")));
    }
    h.push_str("</div>");
    h
}

/// What autopilot did, newest first.
fn autopilot_events(v: &Value, max: usize) -> String {
    let mut h = String::new();
    for e in v["events"].as_array().into_iter().flatten().take(max) {
        let s = |k: &str| e[k].as_str().unwrap_or("");
        let icon = match s("kind") { "call" => "📞", "email" => "✉️", _ => "💬" };
        let line = match s("did") {
            "replied" => format!("Joy wrote: {}", short(s("reply"), 220)),
            "working" => "Joy is answering…".into(),
            "talking" => "Joy is taking this call…".into(),
            "talked" => "Joy talked with them".into(),
            "rang" => format!("It rang: {}", s("why")),
            _ if !s("reply").is_empty() => format!("Joy wrote: {} Left for you: {}", short(s("reply"), 220), s("why")),
            _ => format!("Left for you: {}", s("why")),
        };
        let said = if s("said").is_empty() { String::new() } else { format!("<br><small>\u{201c}{}\u{201d}</small>", esc(&short(s("said"), 120))) };
        h.push_str(&format!("<div class=\"pm-place\"><span>{icon} <b>{}</b>{said}<br><small>{}</small></span></div>", esc(s("who")), esc(&line)));
    }
    h
}

/// Autopilot on the rundown: a bright card with "Turn off" while it's on; one quiet line while it's off.
fn autopilot_card(v: &Value) -> String {
    if v["works_here"] != true { return String::new() }
    if v["on"] != true {
        return format!("<div class=\"pm-tcard p-glass pm-pilot\"><small>Autopilot</small><span>Busy or driving? Joy can answer your calls, texts and email for you.</span><div class=\"pm-tacts\">{}</div></div>",
            send_btn("Set up and turn on", json!({ "type": "open", "app": "settings" }), None, false));
    }
    let until = v["until_text"].as_str().filter(|u| !u.is_empty()).map(|u| format!(" until {}", u.trim_start_matches("at "))).unwrap_or_default();
    let blind = if v["access"] != true && (v["texts"] == true || v["email"] == true) { "<p class=\"pm-note\">Joy can't see new texts and email right now, so she can't answer them. Turn on notification access for Joy.</p><div class=\"pm-btns\"><button class=\"pm-notif-btn primary\">Open notification access</button></div>" } else { "" };
    let stranger = v["who"] == "contacts" && v["events"].as_array().into_iter().flatten().any(|e| e["did"] == "held" && e["kind"] == "text" && e["why"].as_str().is_some_and(|w| w.contains("contacts")));
    let everyone = if stranger { send_btn("Answer people I don't know too", json!({ "type": "autopilot_set", "who": "everyone" }), None, false) } else { String::new() };
    format!("<div class=\"pm-tcard p-glass pm-pilot on\"><small>Autopilot is on{}</small><span>{}</span>{blind}{}<div class=\"pm-tacts\">{everyone}{}</div></div>",
        esc(&until), esc(v["report"].as_str().unwrap_or("")), autopilot_events(v, 4), send_btn("Turn off", json!({ "type": "autopilot_off" }), None, true))
}

/// "Autopilot" at the top of Settings (Android): the switch, who and what Joy answers, and what she did.
fn autopilot_panel(rt: &Runtime) -> String {
    let v = ok(rt.call("autopilot", "status", json!({}))).unwrap_or(Value::Null);
    if v["works_here"] != true { return String::new() }
    let on = v["on"] == true;
    let mut h = String::from("<h4>Autopilot</h4><div class=\"pm-form p-glass pm-autopilot\">");
    if on {
        let until = v["until_text"].as_str().filter(|u| !u.is_empty()).map(|u| format!("until {}", u.trim_start_matches("at "))).unwrap_or_else(|| "until you turn it off".into());
        h.push_str(&format!("<b>On, {}</b><p class=\"pm-hint\">{}</p><div class=\"pm-btns\">{}</div>", esc(&until), esc(v["report"].as_str().unwrap_or("")),
            send_btn("Turn off", json!({ "type": "autopilot_off" }), None, true)));
    } else {
        h.push_str("<b>Off</b><p class=\"pm-hint\">When you turn it on, Joy talks with people for you and says she's your AI assistant. She never agrees to plans, talks money or shares anything about you; those wait for you. \
            Callers get a text from Joy, or talk to her if you turn that on below. Anyone who calls twice in 5 minutes rings through.</p>");
    }
    if v["access"] != true && (v["texts"] == true || v["email"] == true) {
        h.push_str("<p class=\"pm-note\">Joy can't see new texts and email yet, so she can't answer them. Turn on notification access for Joy. If it's already on, turn it off and on again. If Android says \"Restricted setting\", open your phone's Settings, Apps, Joy, tap the three dots and choose Allow restricted settings, then try again.</p><div class=\"pm-btns\"><button class=\"pm-notif-btn primary\">Turn on notifications</button></div>");
    }
    h.push_str(&format!("<label>Your name, as people know you<input class=\"pm-dtext\" id=\"pm-ap-name\" maxlength=\"40\" autocomplete=\"off\" value=\"{}\"></label>\
        <label>Why you can't answer (people see this)<input class=\"pm-dtext\" id=\"pm-ap-note\" maxlength=\"120\" autocomplete=\"off\" placeholder=\"Driving, back around 5\" value=\"{}\"></label>",
        esc(v["name"].as_str().unwrap_or("")), esc(v["note"].as_str().unwrap_or(""))));
    // Each button carries what's typed above, so nothing typed is lost.
    let btn = |label: &str, action: Value, primary: bool| format!("<button class=\"pm-send{}\" data-send=\"{}\" data-fields=\"name:pm-ap-name,note:pm-ap-note\">{}</button>", if primary { " primary" } else { "" }, esc(&action.to_string()), esc(label));
    let set = |k: &str, val: Value| { let mut a = json!({ "type": "autopilot_set" }); a[k] = val; a };
    let who = v["who"].as_str().unwrap_or("contacts");
    h.push_str("<p class=\"pm-hint\">Who Joy answers by herself</p><div class=\"pm-btns pm-apset\">");
    for (id, label) in [("contacts", "My contacts"), ("everyone", "Everyone"), ("ask", "No one, I approve each")] {
        h.push_str(&btn(&format!("{}{label}", if who == id { "✓ " } else { "" }), set("who", json!(id)), who == id));
    }
    h.push_str("</div><p class=\"pm-hint\">What Joy answers</p><div class=\"pm-btns pm-apset\">");
    for (id, label) in [("calls", "Calls"), ("texts", "Texts"), ("email", "Email")] {
        let yes = v[id] == true;
        h.push_str(&btn(&format!("{}{label}", if yes { "✓ " } else { "" }), set(id, json!(!yes)), yes));
    }
    h.push_str("</div>");
    if v["calls"] == true { h.push_str(&autopilot_voice(&v, &btn)) }
    if on { h.push_str(&format!("<div class=\"pm-btns\">{}</div>", btn("Save name and note", json!({ "type": "autopilot_set" }), false))) }
    else {
        h.push_str("<p class=\"pm-hint\">Turn on for</p><div class=\"pm-btns pm-start\">");
        for (label, until) in [("1 hour", "1 hour"), ("4 hours", "4 hours"), ("Until I turn it off", "")] { h.push_str(&btn(label, json!({ "type": "autopilot_on", "until": until }), true)) }
        h.push_str("</div>");
    }
    let events = autopilot_events(&v, 12);
    if !events.is_empty() { h.push_str(&format!("<b>{}</b>{events}", if on { "So far" } else { "Last time" })) }
    h.push_str("</div>");
    h
}

/// "Joy talks to callers" in Autopilot's settings: the switch, and sending declined calls to her line.
fn autopilot_voice(v: &Value, btn: &dyn Fn(&str, Value, bool) -> String) -> String {
    if v["voice"] != true {
        return format!("<p class=\"pm-hint\">Talk to callers</p><p class=\"pm-hint\">Joy can pick up and talk, on the phone line in your JoyCreate. Your PC has to be on. When it isn't, callers get a text.</p><div class=\"pm-btns\">{}</div>",
            btn("Let Joy talk to callers", json!({ "type": "autopilot_voice", "on": true }), false));
    }
    let f = &v["forward"];
    let mut h = format!("<p class=\"pm-hint\">Talk to callers</p><b>On, from {}</b>", esc(v["line"].as_str().unwrap_or("")));
    h.push_str(match v["voice_works"].as_bool() {
        Some(true) => "<p class=\"pm-hint\">The last call got through to Joy.</p>",
        Some(false) => "<p class=\"pm-note\">The last call didn't get to Joy, so she texted the caller. Set up forwarding again below.</p>",
        None => "<p class=\"pm-hint\">Not tried yet. After the step below, ask someone to call you while Autopilot is on.</p>",
    });
    if let Some(how) = f["how"].as_str() { h.push_str(&format!("<p class=\"pm-hint\">{}</p>", esc(how))) }
    h.push_str("<div class=\"pm-btns\">");
    if f["on"].is_string() {
        h.push_str(&btn("Send declined calls to Joy", json!({ "type": "autopilot_forward", "on": true }), v["voice_works"] != true));
        h.push_str(&btn("Stop sending them", json!({ "type": "autopilot_forward", "on": false }), false));
    }
    h.push_str(&btn("Text callers instead", json!({ "type": "autopilot_voice", "on": false }), false));
    h.push_str("</div>");
    if f["can"] == true {
        h.push_str("<p class=\"pm-hint\">This is a setting at your carrier, and it stays until you stop it. With Autopilot off, a call you decline goes to your business line instead of voicemail. Your carrier may charge for forwarded minutes.</p>");
    }
    h
}

/// "Joy in other apps" in Settings (Android): the apps Joy may read and tap in for the owner,
/// and the phone's switch (Settings > Accessibility) that lets her.
fn hands_panel(rt: &Runtime) -> String {
    if !pine_hal::host::installed().is_some_and(|p| p.name() == "android") { return String::new() }
    let v = ok(rt.call("hands", "list", json!({}))).unwrap_or(Value::Null);
    let mut h = String::from("<div class=\"pm-form p-glass pm-hands\"><b>Joy in other apps</b>");
    if v["switch_on"] != true {
        h.push_str("<p class=\"pm-hint\">Joy can read the screen and tap for you inside apps you allow (\"send this to Sam on WhatsApp\"). Android needs a one-time switch first.</p>");
        h.push_str(&send("Turn it on in phone settings", json!({ "type": "hands_setup" }), "primary"));
    } else {
        h.push_str("<p class=\"pm-hint\">On. Joy only looks when you ask her to do something in an app, never in banking, payment or password apps, and asks before tapping anything that sends, pays, buys or deletes.</p>");
    }
    let apps = v["apps"].as_array().cloned().unwrap_or_default();
    if apps.is_empty() {
        h.push_str("<p class=\"pm-hint\">No apps yet. When a job needs one, Joy asks you first.</p>");
    }
    for a in &apps {
        h.push_str(&format!("<div class=\"pm-place\"><span>{}</span>{}</div>", esc(a["name"].as_str().unwrap_or("")),
            send("Remove", json!({ "type": "hands_forbid", "app": a["package"] }), "")));
    }
    h.push_str("</div>");
    h
}

/// "Joy goes first" in Settings: what she brings up without being asked, each with a switch.
fn first_panel(rt: &Runtime) -> String {
    let st = ok(rt.call("first", "status", json!({}))).unwrap_or(Value::Null);
    let mut rows = String::new();
    let row = |name: &str, on: bool, action: Value| format!("<div class=\"pm-frow\"><span>{}</span><button data-send=\"{}\">{}</button></div>", esc(name), esc(&action.to_string()), if on { "On. Turn off" } else { "Off. Turn on" });
    for k in st["kinds"].as_array().into_iter().flatten() {
        let on = k["on"] == true;
        rows.push_str(&row(k["name"].as_str().unwrap_or(""), on, json!({ "type": "first_quiet", "kind": k["kind"], "quiet": on })));
    }
    let ahead = st["ahead"] == true;
    rows.push_str(&row("Replies ready and waiting", ahead, json!({ "type": "ahead", "on": !ahead })));
    format!("<div class=\"pm-form p-glass pm-first\"><b>Joy goes first</b><p class=\"pm-hint\">What Joy brings up without being asked. Swipe the same kind of nudge away twice in a row and she stops sending it; turn it back on here.</p>{rows}\
        <p class=\"pm-hint\">\"Leave now\" needs an event with a time and a place Joy knows on the map (say \"remember this place as Mom's house\" when you're there). The drive time is a guess from the distance, not from traffic. \
        With replies ready and waiting, each message that needs an answer goes to the AI on your PC.</p></div>")
}

/// "How fast Joy is" in Settings: what this phone measured for the newest requests.
fn speed_panel() -> String {
    let all = crate::speed::list();
    let lines = crate::speed::summary(&all);
    let body: String = if lines.is_empty() {
        "<p class=\"pm-hint\">Nothing measured yet. Ask Joy a few things out loud and come back.</p>".into()
    } else {
        lines.iter().map(|l| format!("<p class=\"pm-hint\">{}</p>", esc(l))).collect()
    };
    let btn = if all.is_empty() { String::new() } else { format!("<div class=\"pm-btns\"><button data-send=\"{}\">Start counting again</button></div>", esc(&json!({ "type": "speed_clear" }).to_string())) };
    format!("<div class=\"pm-form p-glass pm-speed\"><b>How fast Joy is</b>{body}<p class=\"pm-hint\">Only times are kept, never what you asked.</p>{btn}</div>")
}

fn quick_off_flag() -> std::path::PathBuf { pine_core::runtime_dir().join("joy-quick-off") }

/// Quick jobs on the phone are on unless the owner turned them off. Called once at start.
pub fn load_quick() { pine_agent::fallback::set_quick(!quick_off_flag().exists()) }

/// "Where Joy thinks" in Settings: what is answered on the phone and what goes to the PC or cloud.
fn thinks_panel() -> String {
    let on = pine_agent::fallback::quick();
    let btn = format!("<button data-send=\"{}\">{}</button>", esc(&json!({ "type": "quick_phone", "on": !on }).to_string()),
        if on { "Send everything to JoyCreate" } else { "Do quick things on the phone" });
    let text = if on {
        "Quick things (a timer, an alarm, the weather, the battery, a sum, \"remember that…\") are done right on this phone: instant, and nothing leaves it. \
         Everything else goes to JoyCreate on your PC, then your cloud. If neither answers, the phone's own AI does."
    } else {
        "Everything goes to JoyCreate on your PC, then your cloud. The phone only answers by itself when neither can be reached."
    };
    format!("<div class=\"pm-form p-glass pm-thinks\"><b>Where Joy thinks</b><p class=\"pm-hint\">{}</p><div class=\"pm-btns\">{btn}</div></div>", esc(text))
}

/// "Stay linked" in Settings (Android): whether the phone keeps talking to the PC when Joy
/// isn't on screen. Without it the PC shows the phone as offline soon after the owner leaves Joy.
fn link_panel() -> String {
    let Some(host) = pine_hal::host::installed().filter(|p| p.name() == "android") else { return String::new() };
    let Ok(st) = host.call("link.status", Value::Null) else { return String::new() };
    let (text, buttons) = link_part(&st);
    let btns: String = buttons.iter().map(|(label, send)| format!("<button data-send=\"{}\">{}</button>", esc(&send.to_string()), esc(label))).collect();
    format!("<div class=\"pm-form p-glass pm-link\"><b>Stay linked</b><p class=\"pm-hint\">{}</p><div class=\"pm-btns\">{btns}</div></div>", esc(&text))
}

/// The words and buttons of "Stay linked" for what the phone reports.
fn link_part(st: &Value) -> (String, Vec<(&'static str, Value)>) {
    if st["on"] != true {
        return ("Off. Joy talks to your PC only while it's on screen, so your PC shows this phone as offline soon after you leave Joy or lock the phone. \
                 Turn this on to keep them linked. It uses some battery, and a small \"Joy is linked\" notice stays in your notifications.".into(),
            vec![("Stay linked to my PC", json!({ "type": "stay_linked", "on": true }))]);
    }
    let mut text = String::from(if st["running"] == true {
        "On. Joy stays linked to your PC with the screen off or another app in front."
    } else {
        "On, but the phone stopped it. Leave Settings and come back, and it starts again."
    });
    let mut buttons = Vec::new();
    if st["unrestricted"] != true {
        text.push_str(" The phone can still cut it off when it has been lying still for a while. To stop that, open Joy's battery setting and choose Unrestricted.");
        buttons.push(("Joy's battery setting", json!({ "type": "phone_settings", "page": "joy" })));
    }
    buttons.push(("Stop staying linked", json!({ "type": "stay_linked", "on": false })));
    (text, buttons)
}

/// "Phone's own AI" in PineOS Settings (Android): a small language model kept on the phone, so
/// Joy can still answer questions when the PC can't be reached or is out of credit. The phone
/// reports its state through `ai.local` (op "status"): none, downloading, ready or failed.
fn phone_ai_panel() -> String {
    let Some(host) = pine_hal::host::installed().filter(|p| p.name() == "android") else { return String::new() };
    let Ok(st) = host.call("ai.local", json!({ "op": "status" })) else { return String::new() };
    let btn = |op: &str, label: &str, cls: &str| format!("<button class=\"{cls}\" data-send=\"{}\">{}</button>",
        esc(&json!({ "type": "phone_ai", "op": op }).to_string()), esc(label));
    let mb = st["mb"].as_u64().unwrap_or(550);
    let (text, btns) = match st["state"].as_str().unwrap_or("none") {
        "ready" => (format!("On. When your PC can't be reached or is out of credit, Joy answers questions with the AI on this phone. \
                     It can't do PC jobs, and it's slower and simpler than Joy on your PC. Nothing leaves the phone.{}", weights_line(&st)),
                    btn("remove", &format!("Remove ({mb} MB)"), "")),
        "downloading" => (format!("Downloading… {}%. You can leave this page; it keeps going.", st["percent"].as_u64().unwrap_or(0)),
                          btn("stop", "Stop", "")),
        "too_small" => (st["error"].as_str().unwrap_or("This phone doesn't have enough memory for its own AI.").to_string(), String::new()),
        state => {
            let mut t = format!("Off. Download a small AI ({mb} MB) so Joy can still answer questions when your PC can't be reached. \
                                 It runs on this phone only. Best on Wi-Fi.");
            if state == "failed" { t = format!("{} {t}", st["error"].as_str().unwrap_or("The last download didn't finish.")) }
            (t, btn("get", "Download on Wi-Fi", "primary") + &btn("get_cell", "Download now, cell data OK", ""))
        }
    };
    let (mini_text, mini_btns) = mini_part(&st, &btn);
    let mini = if mini_text.is_empty() { String::new() } else {
        format!("<p class=\"pm-hint pm-mini\">{}</p><div class=\"pm-btns\">{mini_btns}</div>", esc(&mini_text))
    };
    format!("<div class=\"pm-form p-glass pm-phoneai\"><b>Phone's own AI</b><p class=\"pm-hint\">{}</p><div class=\"pm-btns\">{btns}</div>{mini}</div>", esc(&text))
}

/// The tuned model's lines in "Phone's own AI": a second small file, taught Joy's quick jobs, so
/// the phone understands them in the owner's own words (crates/pine-agent/src/mini.rs). Nothing
/// is shown while no tuned file is out (`mini_state` "off").
fn mini_part(st: &Value, btn: &dyn Fn(&str, &str, &str) -> String) -> (String, String) {
    let mb = st["mini_mb"].as_u64().unwrap_or(550);
    match st["mini_state"].as_str().unwrap_or("off") {
        "ready" => {
            let checked = pine_receipts::weights::global().zip(st["mini_path"].as_str()).map(|(h, p)| {
                let p = std::path::Path::new(p);
                if h.refused(p) { " Its file was changed since it was checked, so Joy won't use it. Remove it and download it again.".to_string() }
                else { h.entry(p).map(|e| format!(" Checked: fingerprint {}….", &e.sha256[..12])).unwrap_or_default() }
            }).unwrap_or_default();
            (format!("Quick jobs in your own words: on. A second small AI, taught Joy's timers, alarms, sums and weather, picks the job on this phone.{checked}"),
             btn("remove_mini", &format!("Remove ({mb} MB)"), ""))
        }
        "downloading" => (format!("Downloading the quick-jobs AI… {}%.", st["mini_percent"].as_u64().unwrap_or(0)), btn("stop", "Stop", "")),
        state @ ("none" | "failed") => {
            let mut t = format!("Quick jobs in your own words: off. Download a second small AI ({mb} MB), taught Joy's timers, alarms, sums and weather, \
                                 so the phone understands them however you say them, even with no signal.");
            if state == "failed" { t = format!("{} {t}", st["mini_error"].as_str().unwrap_or("The last download didn't finish.")) }
            (t, btn("get_mini", "Download on Wi-Fi", "primary") + &btn("get_mini_cell", "Download now, cell data OK", ""))
        }
        _ => (String::new(), String::new()),
    }
}

/// One sentence on how the phone's AI file was checked (pine_receipts::weights), like
/// JoyCreate's model cards: pinned by Hugging Face's SHA-256, or first seen, or refused.
fn weights_line(st: &Value) -> String {
    let Some(h) = pine_receipts::weights::global() else { return String::new() };
    let Some(path) = st["path"].as_str() else { return String::new() };
    let path = std::path::Path::new(path);
    if h.refused(path) {
        return " The AI file on this phone was changed since it was checked, so Joy won't use it. Remove it and download it again.".into();
    }
    match h.entry(path) {
        Some(e) if e.source == "first-seen" => format!(" Fingerprint {}… kept since it was first seen.", &e.sha256[..12]),
        Some(e) => format!(" Checked: its fingerprint {}… is the one Hugging Face lists.", &e.sha256[..12]),
        None => String::new(),
    }
}

/// "Phone settings" in PineOS Settings: the time and time zone now, and the phone's own
/// settings screens. Android only (an app can't change these itself; Android's screens can).
fn phone_settings_panel() -> String {
    let Some(host) = pine_hal::host::installed().filter(|p| p.name() == "android") else { return String::new() };
    let t = host.call("time.info", Value::Null).unwrap_or(Value::Null);
    let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
    let auto = match (t["auto_time"].as_bool(), t["auto_zone"].as_bool()) {
        (Some(true), Some(true)) => "Set automatically from the network.".to_string(),
        (Some(_), Some(false)) => "Time zone is set by hand. If the time looks wrong, turn on Automatic time zone in Date & time.".to_string(),
        (Some(false), _) => "Time is set by hand. Turn on Automatic date and time in Date & time to keep it right.".to_string(),
        _ => String::new(),
    };
    let clock = if s("zone").is_empty() { String::new() } else {
        format!("<p class=\"pm-clock\"><b>{} · {}</b><br><span class=\"pm-hint\">{} ({}). {}</span></p>",
            esc(&s("time")), esc(&s("date")), esc(&s("name")), esc(&s("zone")), esc(&auto))
    };
    let btn = |page: &str, label: &str, cls: &str| format!("<button class=\"{cls}\" data-send=\"{}\">{}</button>",
        esc(&json!({ "type": "phone_settings", "page": page }).to_string()), esc(label));
    let mut h = format!("<div class=\"pm-form p-glass pm-phoneset\"><b>Phone settings</b>{clock}<div class=\"pm-setgrid\">{}", btn("date", "🕒 Date, time & time zone", "wide"));
    for (id, label) in PHONE_SETTINGS { h.push_str(&btn(id, label, "")) }
    h.push_str(&btn("all", "⚙️ All phone settings", ""));
    h.push_str("</div></div>");
    h
}

/// Where testers' reports go: the address on the Joy Phone support page
/// (joymarketplace.io/joy-phone/support.html).
const FEEDBACK_TO: &str = "troston@joymarketplace.io";

/// "About and feedback" in Settings (Android): which build this is, so a tester can say, and
/// "Report a problem", which opens the phone's email with the build details filled in.
/// iPhone testers use TestFlight's own feedback (shake the phone).
fn about_panel() -> String {
    let Some(host) = pine_hal::host::installed().filter(|p| p.name() == "android") else { return String::new() };
    let Ok(info) = host.call("app.info", Value::Null) else { return String::new() };
    let btn = format!("<button class=\"primary\" data-send=\"{}\">✉️ Report a problem</button>", esc(&json!({ "type": "feedback" }).to_string()));
    format!("<div class=\"pm-form p-glass pm-about\"><b>About and feedback</b><p class=\"pm-hint\">{}</p><div class=\"pm-btns\">{btn}</div></div>",
        esc(&format!("{}. Something broke or felt wrong? Tell us: what you did, what happened, and a screenshot if you can.", version_line(&info))))
}

/// "Joy phone 0.5.0-beta (build 42) · Android 12 · Samsung SM-A215U".
fn version_line(info: &Value) -> String {
    let s = |k: &str| info[k].as_str().unwrap_or("").trim().to_string();
    let mut v = format!("Joy phone {}", if s("version").is_empty() { "beta".into() } else { s("version") });
    if let Some(b) = info["build"].as_u64().filter(|b| *b > 0) { v.push_str(&format!(" (build {b})")) }
    if !s("os").is_empty() { v.push_str(&format!(" · {}", s("os"))) }
    if !s("device").is_empty() { v.push_str(&format!(" · {}", s("device"))) }
    v
}

/// The email a tester starts from: the build details (no chats, files or contacts), and the
/// three things that make a report useful.
fn feedback_mail(info: &Value, mode: &str) -> (String, String) {
    let joy = match mode {
        "" => "unknown",
        m if m.starts_with("local:credit") => "PC out of credit",
        m if m.starts_with("local") => "offline (PC not reached)",
        _ => "connected to JoyCreate",
    };
    let subject = format!("Joy phone beta: problem ({})", version_line(info).trim_start_matches("Joy phone "));
    let body = format!("What I did:\n\n\nWhat happened:\n\n\nWhat I expected:\n\n\n(Attach a screenshot if you can.)\n\n---\n{}\nJoy: {joy}\n", version_line(info));
    (subject, body)
}

/// "Open the time zone settings", "change my brightness": the phone screen for it.
fn settings_ask(text: &str) -> Option<(&'static str, &'static str)> {
    let l = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let wants = ["open ", "change ", "set ", "fix ", "show ", "go to ", "turn on ", "turn off ", "adjust "].iter().any(|p| l.starts_with(p))
        || l.contains("settings");
    if !wants { return None }
    const WORDS: &[(&[&str], &str, &str)] = &[
        (&["time zone", "timezone", "date and time", "date & time", "wrong time"], "date", "Date & time"),
        (&["brightness", "display", "screen timeout", "dark mode", "font size", "text size"], "display", "Display"),
        (&["bluetooth"], "bluetooth", "Bluetooth"),
        (&["sound", "volume", "ringtone", "vibrat"], "sound", "Sounds"),
        (&["mobile data", "mobile network", "cellular", "roaming", "apn"], "mobile", "Mobile network"),
        (&["battery", "power saving"], "battery", "Battery"),
        (&["location", "gps"], "location", "Location"),
        (&["do not disturb", "dnd"], "dnd", "Do not disturb"),
        (&["language", "keyboard"], "language", "Language & keyboard"),
        (&["accessibility"], "accessibility", "Accessibility"),
        (&["lock screen", "fingerprint", "face unlock", "security", "pin code", "password settings"], "security", "Lock screen & security"),
        (&["default apps", "home app", "default browser", "assistant app"], "defaults", "Default apps"),
        (&["storage"], "storage", "Storage"),
        (&["about phone", "software update", "android version"], "about", "About phone"),
    ];
    WORDS.iter().find(|(ws, _, _)| ws.iter().any(|w| l.contains(w))).map(|(_, id, name)| (*id, *name))
        .or_else(|| (l == "open settings" || l == "open phone settings" || l == "open android settings").then_some(("all", "Settings")))
}

/// True on the iPhone and Android apps (not on the PinePhone or in tests).
pub fn on_phone() -> bool { pine_hal::host::installed().is_some_and(|p| matches!(p.name(), "ios" | "android")) }

fn store_name() -> &'static str { if on_ios() { "the App Store" } else { "Google Play" } }

/// The phones show one assistant, Joy. The worker on the PC is "Joy on
/// your PC" there, not a second name. Display only: ids, classes and the
/// lower-case avatar key "atom" are untouched.
pub fn one_name(html: String) -> String {
    if !on_phone() { return html }
    let html = if on_ios() { ios_only(html) } else { html };
    if !(html.contains("ATOM") || html.contains("A.T.O.M")) { return html }
    swap_names(html)
}

/// What the iPhone app leaves out or words its own way, for Apple's rules:
/// no app-store-like screen (the Joy Store is "Web apps" there, without the
/// developer catalog box), and no Joy Wireless plan screen (an iPhone can't
/// read a Joy SIM, and the plan service there is only a practice one).
pub fn ios_only(html: String) -> String {
    if !(html.contains("Joy Store") || html.contains("data-app=\"plan\"") || html.contains("For developers") || html.contains("Joy Wireless plan")) { return html }
    let mut html = html;
    // Tiles and All apps entries for My plan.
    while let Some(at) = html.find("data-app=\"plan\"") {
        let Some(start) = html[..at].rfind("<button") else { break };
        let Some(end) = html[at..].find("</button>").map(|e| at + e + "</button>".len()) else { break };
        html.replace_range(start..end, "");
    }
    // The developer catalog box on the Web apps screen.
    if let (Some(a), Some(b)) = (html.find("<h4>For developers</h4>"), html.find("See docs/STORE.md.</p>")) {
        if a < b { html.replace_range(a..b + "See docs/STORE.md.</p>".len(), ""); }
    }
    const WORDS: &[(&str, &str)] = &[
        ("Apps that work with Joy. Get one and it lands on your home screen; ask Joy to open it or use it.",
         "Websites that work with Joy. Add one to your home screen, then ask Joy to open it or use it."),
        (">Get</button>", ">Add</button>"),
        ("in the Joy Store", "in your web apps"),
        (", and answer questions about your Joy Wireless plan and data", ""),
        ("Joy Store", "Web apps"),
    ];
    for (a, b) in WORDS { if html.contains(a) { html = html.replace(a, b) } }
    html
}


fn swap_names(html: String) -> String {
    const SWAPS: &[(&str, &str)] = &[
        ("Ask Joy or A.T.O.M.", "Ask Joy anything"),
        ("Ask A.T.O.M.", "Ask Joy"),
        ("A.T.O.M.", "Joy"),
        ("Ask ATOM to ", "On my PC, "),
        ("Hand to ATOM", "Do it on my PC"),
        ("I've handed that to ATOM on your PC.", "I'm doing that on your PC."),
        ("I couldn't hand that to ATOM.", "I couldn't start that on your PC."),
        ("Sending that to ATOM on your PC!", "Doing that on your PC!"),
        ("ATOM works on your PC.", "That one needs your PC."),
        ("take jobs for ATOM", "take jobs from your phone"),
        ("ATOM on your PC", "Joy on your PC"),
        ("ATOM is already working on your PC", "I'm already working on your PC"),
        ("ATOM is working on it on your PC", "I'm working on it on your PC"),
        ("ATOM is working", "Working on your PC"),
        ("ATOM is busy on", "I'm busy on"),
        ("ATOM finished it", "All done"),
        ("ATOM finished:", "Done:"),
        ("ATOM couldn't finish", "I couldn't finish"),
        ("ATOM lost track of", "I lost track of"),
        ("ATOM needs your OK", "I need your OK"),
        ("ATOM wants to", "I'd like to"),
        ("ATOM is carrying on", "Carrying on"),
        ("ATOM won't do that", "I won't do that"),
        ("ATOM", "Joy"),
    ];
    let swap = |t: &str| SWAPS.iter().fold(t.to_string(), |h, (a, b)| if h.contains(a) { h.replace(a, b) } else { h });
    // Only the words on screen: the page's scripts and styles stay exactly as written
    // (a swap inside a script string, like 'ATOM is ...' -> 'I'm ...', breaks the script).
    let mut out = String::with_capacity(html.len());
    let mut rest = html.as_str();
    loop {
        let next = ["<script", "<style"].iter().filter_map(|t| rest.find(t).map(|i| (i, *t))).min();
        let Some((at, tag)) = next else { out.push_str(&swap(rest)); break };
        out.push_str(&swap(&rest[..at]));
        let close = if tag == "<script" { "</script>" } else { "</style>" };
        let end = rest[at..].find(close).map(|e| at + e + close.len()).unwrap_or(rest.len());
        out.push_str(&rest[at..end]);
        rest = &rest[end..];
    }
    out
}

/// A whole page: the screen plus the bridge script.
/// The clock is left empty here; bridge.js fills in the device's local time.
pub fn page(screen: &str) -> String {
    let jokes = crate::fun::JOKES;
    format!(
        "<!doctype html><html><head><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1,viewport-fit=cover,user-scalable=no\">\
         <style>html,body{{margin:0;height:100%;background:#06071a;overflow:hidden}}#pine-root,#pine-root>.p-screen{{height:100%}}{PM_CSS}{SPACE_CSS}</style>\
         </head><body><div id=pine-root>{screen}</div><script>{APPS_JS}</script><script>{AVATARS_JS}</script><script>window.pineJokes={jokes};{PLAY_JS}</script><script>{SPACE_JS}</script><script>{ALONG_JS}</script><script>{QUICK_JS}</script><script>{BRIDGE_JS}</script></body></html>"
    )
}

#[cfg(test)]
mod feedback_tests {
    use super::*;

    #[test]
    fn the_report_names_the_build_and_nothing_personal() {
        let info = json!({ "version": "0.5.0-beta", "build": 42, "os": "Android 12", "device": "Samsung SM-A215U" });
        assert_eq!(version_line(&info), "Joy phone 0.5.0-beta (build 42) · Android 12 · Samsung SM-A215U");
        let (subject, body) = feedback_mail(&info, "local");
        assert_eq!(subject, "Joy phone beta: problem (0.5.0-beta (build 42) · Android 12 · Samsung SM-A215U)");
        assert!(body.starts_with("What I did:") && body.contains("Joy: offline (PC not reached)"), "{body}");
        assert!(feedback_mail(&info, "joy-ai").1.contains("connected to JoyCreate"));
        assert!(feedback_mail(&info, "local:credit").1.contains("out of credit"));
        // A debug build has no run number.
        assert_eq!(version_line(&json!({ "version": "0.5.0-beta", "build": 0 })), "Joy phone 0.5.0-beta");
    }
}

#[cfg(test)]
mod settings_tests {
    use super::settings_ask;
    #[test]
    fn asks_find_the_phone_screen() {
        assert_eq!(settings_ask("Open the time zone settings").map(|x| x.0), Some("date"));
        assert_eq!(settings_ask("change my time zone").map(|x| x.0), Some("date"));
        assert_eq!(settings_ask("turn on bluetooth").map(|x| x.0), Some("bluetooth"));
        assert_eq!(settings_ask("set the brightness").map(|x| x.0), Some("display"));
        assert_eq!(settings_ask("open settings").map(|x| x.0), Some("all"));
        assert_eq!(settings_ask("what time is it"), None);
        assert_eq!(settings_ask("set a timer for 5 minutes"), None);
        assert_eq!(settings_ask("set an alarm for the time I wake up"), None);
        assert_eq!(settings_ask("turn on the flashlight"), None);
    }
}

#[cfg(test)]
mod one_name_tests {
    #[test]
    fn words_change_scripts_do_not() {
        let page = "<b>ATOM is working</b><script>say('ATOM is already working on your PC.')</script><style>/* ATOM */</style><i>Ask A.T.O.M.</i>".to_string();
        let out = super::swap_names(page);
        assert_eq!(out, "<b>Working on your PC</b><script>say('ATOM is already working on your PC.')</script><style>/* ATOM */</style><i>Ask Joy</i>");
    }

    #[test]
    fn iphone_leaves_out_plan_and_catalog() {
        let page = "<div><button class=\"p-app\" data-app=\"notes\"><span>Notes</span></button><button class=\"p-app\" data-app=\"plan\"><i><svg></svg></i><span>My plan</span></button>\
            <button class=\"pm-sapp pm-home-app\" data-app=\"plan\" data-key=\"app:plan\"><span>My plan</span></button></div>\
            <b>Joy Store</b><span>Apps that work with Joy. Get one and it lands on your home screen; ask Joy to open it or use it.</span>\
            <button class=\"a-chip on\">Get</button><h4>Add your own</h4><h4>For developers</h4><div><input></div><p class=\"a-quiet\">An app joins Joy. See docs/STORE.md.</p><b>end</b>".to_string();
        let out = super::ios_only(page);
        assert!(!out.contains("plan"), "{out}");
        assert!(out.contains("data-app=\"notes\""));
        assert!(out.contains("<b>Web apps</b>") && !out.contains("Joy Store"));
        assert!(out.contains(">Add</button>") && out.contains("Websites that work with Joy"));
        assert!(!out.contains("developers") && !out.contains("STORE.md") && out.contains("<h4>Add your own</h4>") && out.ends_with("<b>end</b>"));
    }
}

#[cfg(test)]
mod step_tests {
    #[test]
    fn atom_steps_read_plainly() {
        assert_eq!(super::plain_step("os:email_send: to pat@example.com, subject Hi"), "send an email: to pat@example.com, subject Hi");
        assert_eq!(super::plain_step("os:file_write: C:\\notes.txt"), "save a file on your PC: C:\\notes.txt");
        assert_eq!(super::plain_step("os:window_focus"), "do this on your PC: window focus");
        assert_eq!(super::plain_step("Send the weekly report"), "Send the weekly report");
        assert_eq!(super::plain_step("Note: check this"), "Note: check this");
    }
}

#[cfg(test)]
mod email_tests {
    use super::email_request;
    fn e(t: &str) -> Option<(String, String)> { email_request(t) }

    #[test]
    fn understands_email_requests() {
        assert_eq!(e("Email Sam about the flower order"), Some(("Sam".into(), "the flower order".into())));
        assert_eq!(e("write an email to the supplier about the flower order."), Some(("supplier".into(), "the flower order".into())));
        assert_eq!(e("send an email to mom saying I'll be late"), Some(("mom".into(), "I'll be late".into())));
        assert_eq!(e("email bob@example.com: meeting moved to 3"), Some(("bob@example.com".into(), "meeting moved to 3".into())));
        assert_eq!(e("email Sam"), Some(("Sam".into(), "".into())));
        // However the owner puts it.
        assert_eq!(e("send a test email to troston@motashops.com"), Some(("troston@motashops.com".into(), "".into())));
        assert_eq!(e("Joy, can you send an email to bob@example.com about lunch?"), Some(("bob@example.com".into(), "lunch".into())));
        assert_eq!(e("please send a quick email to Sam saying thanks"), Some(("Sam".into(), "thanks".into())));
        assert_eq!(e("send Sam an email about the order"), Some(("Sam".into(), "the order".into())));
        assert_eq!(e("send bob@example.com an email"), Some(("bob@example.com".into(), "".into())));
        assert_eq!(e("I need to email Sam about Friday"), Some(("Sam".into(), "Friday".into())));
        assert_eq!(e("shoot an email to Sam about the invoice"), Some(("Sam".into(), "the invoice".into())));
        assert_eq!(e("send an email"), None);
        assert_eq!(e("send a text to Sam saying hi"), None);
        assert_eq!(e("send Mom a message about the email I got"), None);
        assert_eq!(e("what's in my email"), None);
        assert_eq!(e("emails from today"), None);
        assert_eq!(e("set a timer for 5 minutes"), None);
    }
}

#[cfg(test)]
mod share_link_tests {
    use super::share_link;
    #[test]
    fn the_tuned_ai_is_offered_only_when_one_is_out() {
        let btn = |op: &str, label: &str, _: &str| format!("[{op}:{label}]");
        use serde_json::json;
        let part = |v: serde_json::Value| super::mini_part(&v, &btn);
        assert_eq!(part(json!({ "mini_state": "off" })), (String::new(), String::new()));
        assert_eq!(part(json!({})).0, "", "an older app build says nothing about it");
        let (t, b) = part(json!({ "mini_state": "none", "mini_mb": 522 }));
        assert!(t.contains("522 MB") && b.contains("[get_mini:") && b.contains("[get_mini_cell:"));
        let (t, _) = part(json!({ "mini_state": "failed", "mini_error": "The download stopped (x)." }));
        assert!(t.starts_with("The download stopped (x)."));
        assert!(part(json!({ "mini_state": "downloading", "mini_percent": 40 })).0.contains("40%"));
        let (t, b) = part(json!({ "mini_state": "ready" }));
        assert!(t.contains("on.") && b.contains("[remove_mini:"));
    }

    #[test]
    fn stay_linked_says_what_the_phone_reports() {
        use serde_json::json;
        let (t, b) = super::link_part(&json!({ "on": false }));
        assert!(t.starts_with("Off.") && b.len() == 1 && b[0].1["on"] == true);
        let (t, b) = super::link_part(&json!({ "on": true, "running": true, "unrestricted": false }));
        assert!(t.starts_with("On.") && t.contains("Unrestricted"));
        assert_eq!(b[0].1, json!({ "type": "phone_settings", "page": "joy" }));
        assert_eq!(b[1].1, json!({ "type": "stay_linked", "on": false }));
        let (t, b) = super::link_part(&json!({ "on": true, "running": true, "unrestricted": true }));
        assert!(!t.contains("Unrestricted") && b.len() == 1);
        assert!(super::link_part(&json!({ "on": true, "running": false, "unrestricted": true })).0.contains("stopped it"));
        // The buttons are messages the screen can send.
        for (_, send) in super::link_part(&json!({ "on": true })).1 {
            assert!(serde_json::from_value::<super::UiAction>(send).is_ok());
        }
    }

    #[test]
    fn welcome_says_how_to_connect() {
        let a = super::welcome(false);
        assert!(a.contains("Scan the code") && a.contains("Phone's own AI"));
        assert!(!super::welcome(true).contains("Phone's own AI"), "the iPhone has no on-phone model");
    }

    #[test]
    fn app_requests_go_to_app_builder() {
        let j = super::app_request("Joy, make me an app that tracks my flower orders").unwrap();
        assert!(j.contains("App Builder") && j.contains("tracks my flower orders") && j.contains("Joy Store"), "{j}");
        assert!(super::app_request("make an app").is_none());
        assert!(super::app_request("make me a sandwich").is_none());
    }

    #[test]
    fn short_links() {
        assert_eq!(share_link("get this https://joy.joymarketplace.io/s/k7Pq2xA9."), Some("https://joy.joymarketplace.io/s/k7Pq2xA9".into()));
        assert_eq!(share_link("joy.joymarketplace.io/s/k7Pq2xA9"), Some("https://joy.joymarketplace.io/s/k7Pq2xA9".into()));
        assert_eq!(share_link("http://joy.joymarketplace.io/s/k7Pq2xA9"), None);
        assert_eq!(share_link("https://example.com/s/ab"), None);
        assert_eq!(share_link("https://example.com/docs/s/abc-def"), None);
        assert_eq!(share_link("see https://news.site/sports"), None);
        let long = format!("joyshare-{}", "A".repeat(40));
        assert_eq!(share_link(&format!("here {long}")), Some(long));
    }
}
