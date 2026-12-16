//! Stand-in for the Android/iOS app around the web view, for testing the
//! page on a desktop: prints the page as one JSON string, then answers each
//! action line on stdin with the new screen as a JSON string. Hardware is
//! simulated unless PINEOS_HAL says otherwise.
//!   cargo run -p pine-mobile --example webview_host
use std::io::{BufRead, Write};

fn main() {
    if std::env::var_os("PINEOS_HAL").is_none() { std::env::set_var("PINEOS_HAL", "sim") }
    // Every run starts with a fresh home screen layout.
    let dir = std::env::temp_dir().join("pine-webview-host");
    for f in ["pins.json", "home.json", "atom.json", "triage.json", "chat.json"] { let _ = std::fs::remove_file(dir.join(f)); }
    // A Joy connection left behind by a run that stopped early must not leak into the next one.
    if std::env::var_os("PINEOS_TEST_KEEP_JOY").is_none() { let _ = std::fs::remove_file(dir.join("joy.json")); }
    let rt = pine_mobile::start(None, Some(dir));
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(&rt.ui_page()).unwrap()).unwrap();
    out.flush().unwrap();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        // `{"bus": "service.method", "params": {...}}`: a bus call, as the app's own code makes
        // (Android's background checks), answered with the bus's response.
        if let Some(v) = serde_json::from_str::<serde_json::Value>(&line).ok().filter(|v| v["bus"].is_string()) {
            let (svc, m) = v["bus"].as_str().unwrap_or("").split_once('.').unwrap_or(("", ""));
            writeln!(out, "{}", serde_json::to_string(&rt.call(svc, m, v["params"].clone())).unwrap()).unwrap();
            out.flush().unwrap();
            continue;
        }
        writeln!(out, "{}", serde_json::to_string(&rt.ui_action(&line)).unwrap()).unwrap();
        out.flush().unwrap();
    }
}
