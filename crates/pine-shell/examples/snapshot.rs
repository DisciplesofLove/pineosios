//! Render the shell to static HTML for previews: `cargo run -p pine-shell --example snapshot -- out.html [chat]`
use pine_shell::{render_html, sample, Page};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "shell.html".into());
    let mode = args.get(1).map(String::as_str).unwrap_or("home");
    let mut state = sample(mode == "chat");
    if mode == "phone" { state.page = Some(Page::Phone { view: pine_shell::PhoneView { call_state: "idle".into(), tab: "keypad".into(), ..Default::default() } }) }
    // Joy Wireless "My plan": `plan` (active line) or `plan-new` (SIM without service).
    if mode == "plan" || mode == "plan-new" {
        let r = serde_json::json!({
            "backend": "reach-mock",
            "sim": { "present": true, "iccid": "89012601234567890121" },
            "line": if mode == "plan" { serde_json::json!({ "number": "+12065550121", "status": "active", "plan": { "name": "Joy Plus", "price_cents": 3000 } }) } else { serde_json::Value::Null },
            "usage": { "data_used_mb": 7270, "data_cap_mb": 20480, "minutes": 112, "texts": 340, "cycle_ends": "2026-12-24", "days_left": 12 },
            "network": { "registered": true, "operator": "Joy Wireless", "tech": "LTE", "signal": 74, "volte": true },
            "plans": [
                { "id": "joy-start", "name": "Joy Start", "price_cents": 1500, "data_gb": 5 },
                { "id": "joy-plus", "name": "Joy Plus", "price_cents": 3000, "data_gb": 20 },
                { "id": "joy-unlimited", "name": "Joy Unlimited", "price_cents": 4500, "data_gb": null },
            ],
        });
        state.page = Some(Page::Plan { plan: pine_shell::PlanView::from_bus(&r) });
    }
    let body = render_html(state);
    let html = format!("<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=360\"></head><body>{body}</body></html>");
    std::fs::write(&out, html).unwrap();
    eprintln!("wrote {out}");
}
