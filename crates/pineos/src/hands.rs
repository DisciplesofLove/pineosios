//! Joy inside the phone's other apps (Stage 3): which apps the owner lets
//! Joy read and tap in, and which taps still need the owner's OK.
//!
//! The reading and tapping itself is the phone's: on Android an
//! accessibility service (android/.../JoyHands.kt) that the owner turns on
//! once. The list of allowed apps lives here, in `joy-hands.json`, and goes
//! with every call so the phone side can check it too. iPhone doesn't let
//! apps do this; on the PinePhone it waits for a later step.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct App { pub package: String, pub name: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hands {
    pub apps: Vec<App>,
    /// The latest screen.read, so a tap by number knows what the item says.
    #[serde(skip)]
    pub last: Option<Value>,
}

/// Words on a button that make a tap need the owner's yes: it sends,
/// pays, buys, deletes, calls or shares something.
const RISKY: &[&str] = &[
    "send", "post", "pay", "buy", "purchase", "order", "checkout", "check out", "confirm", "delete", "remove", "erase",
    "call", "share", "publish", "submit", "transfer", "subscribe", "book", "reserve", "accept", "approve", "sign",
    "uninstall", "block", "report", "unfollow", "unfriend", "donate", "bid", "place order", "agree", "allow",
    "reply all", "forward", "upload", "tweet", "send money", "request", "withdraw", "cancel subscription", "log out", "sign out",
];

/// Apps Joy never uses, whatever the list says (the phone side has the same rule).
const NEVER: &[&str] = &["bank", "pay", "wallet", "venmo", "cash", "zelle", "chase", "wellsfargo", "capitalone", "coinbase", "crypto",
    "authenticator", "password", "1password", "lastpass", "bitwarden", "dashlane", "keepass", "com.android.settings", "securitycenter", "org.pineos.app"];

pub fn never(package: &str, name: &str) -> bool {
    let p = package.to_lowercase();
    let n = name.to_lowercase();
    NEVER.iter().any(|w| p.contains(w)) || ["bank", "wallet", "password", "authenticator", "pay"].iter().any(|w| n.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w))
}

/// A tap on something with these words needs the owner's OK.
pub fn risky(label: &str) -> bool {
    let l = format!(" {} ", label.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>());
    // Icon buttons with no words at all could be anything: ask.
    if l.trim().is_empty() { return true }
    RISKY.iter().any(|w| l.contains(&format!(" {w} ")) || l.contains(&format!(" {w}s ")) || l.contains(&format!(" {w}ing ")))
}

impl Hands {
    pub fn allowed(&self, package: &str) -> bool { self.apps.iter().any(|a| a.package == package) }

    pub fn packages(&self) -> Value { json!(self.apps.iter().map(|a| a.package.as_str()).collect::<Vec<_>>()) }

    /// The words of item `n` (or the words asked for) on the latest screen.
    pub fn label(&self, args: &Value) -> String {
        if let Some(t) = args.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty()) { return t.to_string() }
        let n = args.get("item").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
        self.last.as_ref().and_then(|s| s["items"].as_array()).and_then(|items| items.iter().find(|i| i["n"].as_u64() == n))
            .and_then(|i| i["text"].as_str()).unwrap_or("").to_string()
    }

    /// Which app on the phone `want` names, from the phone's list of apps
    /// (`[{name, package}]`).
    pub fn pick(installed: &Value, want: &str) -> Result<App, String> {
        let w = want.trim().to_lowercase();
        if w.is_empty() { return Err("Which app?".into()) }
        let apps: Vec<App> = installed.as_array().into_iter().flatten().filter_map(|a| Some(App {
            name: a["name"].as_str()?.to_string(), package: a["package"].as_str()?.to_string() })).collect();
        apps.iter().find(|a| a.name.to_lowercase() == w || a.package.to_lowercase() == w)
            .or_else(|| apps.iter().find(|a| a.name.to_lowercase().starts_with(&w)))
            .or_else(|| apps.iter().find(|a| a.name.to_lowercase().contains(&w)))
            .cloned().ok_or_else(|| format!("I can't find an app called {want} on this phone."))
    }

    pub fn allow(&mut self, app: App) -> Result<Value, String> {
        if never(&app.package, &app.name) {
            return Err(format!("Joy stays out of {}: banking, payment, password and settings apps are off limits, to keep your money and accounts safe.", app.name));
        }
        if !self.allowed(&app.package) { self.apps.push(app.clone()) }
        self.apps.sort_by_key(|a| a.name.to_lowercase());
        Ok(json!({ "allowed": app.name, "package": app.package }))
    }

    pub fn forbid(&mut self, want: &str) -> Result<Value, String> {
        let w = want.trim().to_lowercase();
        let before = self.apps.len();
        self.apps.retain(|a| a.name.to_lowercase() != w && a.package.to_lowercase() != w && !a.name.to_lowercase().starts_with(&w));
        if self.apps.len() == before { return Err(format!("{want} wasn't on Joy's list.")) }
        Ok(json!({ "removed": want }))
    }

    /// What screen.read hands the agent: the phone's answer, or why not.
    pub fn after_read(&mut self, r: Value) -> Result<Value, String> {
        let app = r["app"].as_str().unwrap_or("this app").to_string();
        if r["never"] == true {
            return Err(format!("{app} is on screen. Joy stays out of banking, payment, password and settings apps."));
        }
        if r["allowed"] == false {
            return Err(format!("{app} is on screen, and the owner hasn't let Joy use it yet. Ask with hands.allow (app \"{app}\") if the job needs it."));
        }
        self.last = Some(r.clone());
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_taps_need_an_ok() {
        for l in ["Send", "send message", "Pay $12.40", "Place order", "Delete chat", "Voice call", "Share", "", "  "] {
            assert!(risky(l), "{l:?} should need an OK");
        }
        for l in ["Search", "Chats", "Sam Smith", "Type a message", "Back", "Camera roll", "Sender info page"] {
            assert!(!risky(l), "{l:?} is just looking around");
        }
    }

    #[test]
    fn banking_and_password_apps_are_off_limits() {
        let mut h = Hands::default();
        assert!(h.allow(App { package: "com.chase.sig.android".into(), name: "Chase".into() }).is_err());
        assert!(h.allow(App { package: "com.x8bit.bitwarden".into(), name: "Bitwarden".into() }).is_err());
        assert!(h.allow(App { package: "com.example.money".into(), name: "My Bank".into() }).is_err());
        h.allow(App { package: "com.whatsapp".into(), name: "WhatsApp".into() }).unwrap();
        h.allow(App { package: "com.whatsapp".into(), name: "WhatsApp".into() }).unwrap();
        assert_eq!(h.apps.len(), 1);
        assert!(h.allowed("com.whatsapp"));
        h.forbid("whatsapp").unwrap();
        assert!(h.apps.is_empty());
    }

    #[test]
    fn picks_the_app_by_name() {
        let installed = json!([{ "name": "WhatsApp", "package": "com.whatsapp" }, { "name": "WhatsApp Business", "package": "com.whatsapp.w4b" }, { "name": "Maps", "package": "com.google.android.apps.maps" }]);
        assert_eq!(Hands::pick(&installed, "whatsapp").unwrap().package, "com.whatsapp");
        assert_eq!(Hands::pick(&installed, "map").unwrap().name, "Maps");
        assert!(Hands::pick(&installed, "Instagram").is_err());
    }

    #[test]
    fn a_tap_by_number_knows_its_words() {
        let mut h = Hands::default();
        assert!(h.after_read(json!({ "app": "Chase", "allowed": false, "never": true })).is_err());
        let e = h.after_read(json!({ "app": "Telegram", "allowed": false })).unwrap_err();
        assert!(e.contains("hands.allow"), "{e}");
        h.after_read(json!({ "app": "WhatsApp", "allowed": true, "items": [{ "n": 1, "text": "Sam" }, { "n": 2, "text": "Send" }] })).unwrap();
        assert_eq!(h.label(&json!({ "item": 2 })), "Send");
        assert_eq!(h.label(&json!({ "item": "1" })), "Sam");
        assert_eq!(h.label(&json!({ "text": "Pay" })), "Pay");
    }
}
