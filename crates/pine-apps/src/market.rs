//! Joy Store (bus service `store`): a catalog of apps that can be put on the
//! home screen. An app is a small manifest (name, web address, what it's
//! for, optional actions Joy can run), so anyone can publish one; see
//! docs/STORE.md. Apps open in Chromium, or in the phone's own app when it
//! is installed (Android package name).
use crate::{arg_str, contacts::hue, net};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Something Joy can do in an app: a web address with `{q}` for the user's words.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AppAction {
    pub name: String,
    #[serde(default)] pub about: String,
    pub url: String,
    /// "phone" when `{q}` must be a phone number: a contact's name is looked
    /// up in Contacts and the number is sent as digits only.
    #[serde(default)] pub takes: Option<String>,
    /// What Joy says afterwards; `{name}` is who or what was asked for.
    #[serde(default)] pub hint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StoreApp {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)] pub about: String,
    #[serde(default)] pub category: String,
    #[serde(default)] pub developer: String,
    /// Android package to prefer when it's installed on the phone.
    #[serde(default)] pub android: Option<String>,
    #[serde(default)] pub actions: Vec<AppAction>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Store {
    pub installed: Vec<StoreApp>,
    /// Extra catalog: a web address returning a JSON list of manifests.
    #[serde(default)] pub source: Option<String>,
    #[serde(default)] pub remote: Vec<StoreApp>,
    /// Apps made in JoyCreate's App Builder, offered by the owner's PC.
    #[serde(default)] pub mine: Vec<StoreApp>,
    #[serde(skip)] error: Option<String>,
}

impl Default for Store {
    /// A new phone starts with Telegram and WhatsApp on the home screen.
    fn default() -> Self { Store { installed: builtin().into_iter().filter(|a| a.id == "telegram" || a.id == "whatsapp").collect(), source: None, remote: vec![], mine: vec![], error: None } }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Tile { pub id: String, pub name: String, pub letter: String, pub hue: u16,
    /// The app's Android package, when it has one: the phone shows that app's own icon when it is installed.
    #[serde(default)] pub package: String,
    /// The app's web address: its site's own icon stands in when the phone doesn't have the app.
    #[serde(default)] pub site: String,
    /// A picture file with the app's own icon (Android apps on the PinePhone).
    #[serde(default)] pub icon: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StoreRow { pub id: String, pub name: String, pub about: String, pub category: String, pub developer: String, pub letter: String, pub hue: u16, pub installed: bool, pub joy: Vec<String>,
    /// For the app's logo: its Android package and web address.
    #[serde(default)] pub package: String, #[serde(default)] pub site: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StoreView { pub installed: Vec<StoreRow>, pub catalog: Vec<StoreRow>, pub source: Option<String>, pub error: Option<String> }

fn app(id: &str, name: &str, url: &str, category: &str, about: &str, android: Option<&str>, actions: &[(&str, &str, &str)]) -> StoreApp {
    StoreApp { id: id.into(), name: name.into(), url: url.into(), about: about.into(), category: category.into(), developer: String::new(), android: android.map(String::from),
        actions: actions.iter().map(|(n, a, u)| AppAction { name: n.to_string(), about: a.to_string(), url: u.to_string(), takes: None, hint: None }).collect() }
}

/// The catalog that ships with PineOS.
pub fn builtin() -> Vec<StoreApp> {
    vec![
        app("telegram", "Telegram", "https://web.telegram.org/a/", "Chat", "Messages, groups and bots. Your JoyCreate Assistant answers here too.", Some("org.telegram.messenger"),
            &[("message", "Open a chat with a username", "https://t.me/{q}")]),
        {
            let mut w = app("whatsapp", "WhatsApp", "https://web.whatsapp.com", "Chat", "Messages, voice and video calls with your contacts.", Some("com.whatsapp"),
                &[("chat", "Open a chat with a contact or number, to message or call", "https://wa.me/{q}")]);
            w.actions[0].takes = Some("phone".into());
            w.actions[0].hint = Some("Opened your WhatsApp chat with {name}. Tap the phone or camera icon there to call.".into());
            w
        },
        app("tiktok", "TikTok", "https://www.tiktok.com/", "Social", "Short videos.", Some("com.zhiliaoapp.musically"),
            &[("search", "Search videos and people", "https://www.tiktok.com/search?q={q}")]),
        app("instagram", "Instagram", "https://www.instagram.com/", "Social", "Photos, reels and stories.", Some("com.instagram.android"),
            &[("profile", "Open someone's page by username", "https://www.instagram.com/{q}/")]),
        app("facebook", "Facebook", "https://www.facebook.com/", "Social", "Friends, groups and Marketplace.", Some("com.facebook.katana"),
            &[("search", "Search people, pages and groups", "https://www.facebook.com/search/top?q={q}")]),
        app("messenger", "Messenger", "https://www.messenger.com/", "Chat", "Facebook messages and calls.", Some("com.facebook.orca"), &[]),
        app("snapchat", "Snapchat", "https://www.snapchat.com/", "Social", "Snaps, chat and stories.", Some("com.snapchat.android"), &[]),
        app("x", "X", "https://x.com/", "Social", "Posts and news, formerly Twitter.", Some("com.twitter.android"),
            &[("search", "Search posts", "https://x.com/search?q={q}")]),
        app("maps", "Maps", "https://www.openstreetmap.org", "Travel", "OpenStreetMap: find places and directions.", None,
            &[("find", "Find a place", "https://www.openstreetmap.org/search?query={q}")]),
        app("wikipedia", "Wikipedia", "https://en.m.wikipedia.org", "Reference", "The free encyclopedia.", None,
            &[("look up", "Look something up", "https://en.m.wikipedia.org/wiki/Special:Search?search={q}")]),
        app("youtube", "YouTube", "https://m.youtube.com", "Video", "Watch and search videos.", Some("com.google.android.youtube"),
            &[("search", "Search videos", "https://m.youtube.com/results?search_query={q}")]),
        app("google", "Google", "https://www.google.com/", "Google", "Search the web.", Some("com.google.android.googlequicksearchbox"),
            &[("search", "Search the web", "https://www.google.com/search?q={q}")]),
        app("gmail", "Gmail", "https://mail.google.com/", "Google", "Your Google email.", Some("com.google.android.gm"), &[]),
        app("google-maps", "Google Maps", "https://maps.google.com/", "Google", "Places, traffic and directions.", Some("com.google.android.apps.maps"),
            &[("find", "Find a place", "https://www.google.com/maps/search/?api=1&query={q}")]),
        app("google-drive", "Google Drive", "https://drive.google.com/", "Google", "Your files in Google.", Some("com.google.android.apps.docs"), &[]),
        app("google-docs", "Google Docs", "https://docs.google.com/", "Google", "Write and share documents.", Some("com.google.android.apps.docs.editors.docs"), &[]),
        app("google-photos", "Google Photos", "https://photos.google.com/", "Google", "Your photos and albums.", Some("com.google.android.apps.photos"), &[]),
        app("google-calendar", "Google Calendar", "https://calendar.google.com/", "Google", "Your Google events.", Some("com.google.android.calendar"), &[]),
        app("google-meet", "Google Meet", "https://meet.google.com/", "Google", "Video calls.", Some("com.google.android.apps.tachyon"), &[]),
        app("netflix", "Netflix", "https://www.netflix.com/", "Video", "Shows and movies.", Some("com.netflix.mediaclient"), &[]),
        app("amazon", "Amazon", "https://www.amazon.com/", "Shopping", "Shop and track orders.", Some("com.amazon.mShop.android.shopping"),
            &[("search", "Search products", "https://www.amazon.com/s?k={q}")]),
        app("uber", "Uber", "https://m.uber.com/", "Travel", "Get a ride.", Some("com.ubercab"), &[]),
        app("reddit", "Reddit", "https://www.reddit.com/", "Social", "Communities and discussions.", Some("com.reddit.frontpage"),
            &[("search", "Search posts", "https://www.reddit.com/search/?q={q}")]),
        app("discord", "Discord", "https://discord.com/app", "Chat", "Servers, voice and chat.", Some("com.discord"), &[]),
        app("element", "Element", "https://app.element.io", "Chat", "Matrix chat: open, encrypted messaging.", Some("im.vector.app"), &[]),
        app("mail", "Proton Mail", "https://mail.proton.me", "Mail", "Private email.", Some("ch.protonmail.android"), &[]),
        app("music", "Spotify", "https://open.spotify.com", "Music", "Music and podcasts.", Some("com.spotify.music"),
            &[("play", "Search for music", "https://open.spotify.com/search/{q}")]),
        app("translate", "Translate", "https://translate.google.com", "Tools", "Translate between languages.", None,
            &[("translate", "Translate some words", "https://translate.google.com/?sl=auto&text={q}")]),
        app("github", "GitHub", "https://github.com", "Developer", "Code and projects.", Some("com.github.android"),
            &[("search", "Search projects", "https://github.com/search?q={q}")]),
    ]
}

/// The built-in catalog, made once.
pub fn catalog() -> &'static [StoreApp] { BUILTIN.get_or_init(builtin) }

/// The Android package of a built-in catalog app, by exact name or id, for its page in Google Play.
pub fn package_for(name: &str) -> Option<String> {
    let w = name.trim().to_lowercase();
    BUILTIN.get_or_init(builtin).iter().find(|a| a.id == w || a.name.to_lowercase() == w).and_then(|a| a.android.clone())
}

fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn web(url: &str) -> bool { url.starts_with("https://") || url.starts_with("http://") }

/// Check a manifest from outside before it goes anywhere near the home screen.
pub fn check(mut a: StoreApp) -> Result<StoreApp, String> {
    a.name = a.name.trim().chars().take(30).collect();
    if a.name.is_empty() { return Err("The app needs a name".into()) }
    if !web(&a.url) { return Err(format!("{}: the address must start with https:// or http://", a.name)) }
    a.id = slug(if a.id.trim().is_empty() { &a.name } else { &a.id });
    if a.id.is_empty() { return Err("The app needs an id".into()) }
    a.about = a.about.chars().take(160).collect();
    a.actions.retain(|x| web(&x.url) && !x.name.trim().is_empty());
    a.actions.truncate(8);
    Ok(a)
}

impl Store {
    fn all(&self) -> Vec<&StoreApp> {
        // Installed copies win, then the owner's own apps, the built-in catalog, then the extra one.
        let mut v: Vec<&StoreApp> = self.installed.iter().collect();
        let (b, r) = (BUILTIN.get_or_init(builtin), &self.remote);
        for a in self.mine.iter().chain(b.iter()).chain(r.iter()) { if !v.iter().any(|x| x.id == a.id) { v.push(a) } }
        v
    }

    /// By id or by name ("telegram", "Proton Mail", "spotify").
    pub fn find(&self, who: &str) -> Option<&StoreApp> {
        let w = who.trim().to_lowercase();
        let w = w.strip_prefix("the ").unwrap_or(&w).trim_end_matches(" app");
        if w.is_empty() { return None }
        let all = self.all();
        all.iter().find(|a| a.id == w || a.name.to_lowercase() == w)
            .or_else(|| all.iter().find(|a| a.name.to_lowercase().starts_with(w) || a.name.to_lowercase().split(' ').any(|p| p == w)))
            .copied()
    }

    pub fn is_installed(&self, id: &str) -> bool { self.installed.iter().any(|a| a.id == id) }

    pub fn tiles(&self) -> Vec<Tile> {
        self.installed.iter().map(|a| Tile { id: a.id.clone(), name: a.name.clone(), letter: a.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), hue: hue(&a.id), package: a.android.clone().unwrap_or_default(), site: a.url.clone(), icon: String::new() }).collect()
    }

    fn row(&self, a: &StoreApp) -> StoreRow {
        StoreRow { id: a.id.clone(), name: a.name.clone(), about: a.about.clone(), category: a.category.clone(), developer: a.developer.clone(),
            letter: a.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), hue: hue(&a.id), installed: self.is_installed(&a.id),
            joy: a.actions.iter().map(|x| x.name.clone()).collect(), package: a.android.clone().unwrap_or_default(), site: a.url.clone() }
    }

    fn launch(a: &StoreApp, url: String) -> Value { json!({ "launch": url, "package": a.android, "app": a.name }) }

    /// The action `launch`/`run` would use for these arguments, if any.
    pub fn action_for(&self, a: &Value) -> Option<AppAction> {
        let app = self.find(arg_str(a, "id").or_else(|| arg_str(a, "app")).or_else(|| arg_str(a, "name"))?)?;
        let q = arg_str(a, "q").or_else(|| arg_str(a, "query")).map(str::trim).filter(|q| !q.is_empty())?;
        let _ = q;
        match arg_str(a, "action").map(str::to_lowercase) {
            Some(n) => app.actions.iter().find(|x| x.name.to_lowercase() == n).or(app.actions.first()).cloned(),
            None => app.actions.first().cloned(),
        }
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let named = |s: &Store| -> Result<StoreApp, String> {
            let who = arg_str(a, "id").or_else(|| arg_str(a, "app")).or_else(|| arg_str(a, "name")).ok_or("Which app?")?;
            s.find(who).cloned().ok_or_else(|| format!("There's no app called '{who}' in the Joy Store"))
        };
        Ok(match method {
            "catalog" | "list" => (json!(self.all().into_iter().map(|x| json!({ "name": x.name, "about": x.about, "installed": self.is_installed(&x.id) })).collect::<Vec<_>>()), false),
            "tiles" => (json!(self.tiles()), false),
            "install" => {
                let app = named(self)?;
                if self.is_installed(&app.id) { return Ok((json!({ "installed": app.name, "already": true }), false)) }
                let name = app.name.clone();
                self.installed.push(app);
                (json!({ "installed": name }), true)
            }
            "remove" | "uninstall" => {
                let app = named(self)?;
                if !self.is_installed(&app.id) { return Err(format!("{} isn't installed", app.name)) }
                self.installed.retain(|x| x.id != app.id);
                (json!({ "removed": app.name }), true)
            }
            // Open an app, or run one of its actions with the user's words.
            "launch" | "open" | "run" => {
                let app = named(self)?;
                let q = arg_str(a, "q").or_else(|| arg_str(a, "query")).map(str::trim).filter(|q| !q.is_empty());
                let action = arg_str(a, "action").map(str::to_lowercase);
                let act = match (&action, q) {
                    (Some(n), _) => app.actions.iter().find(|x| x.name.to_lowercase() == *n).or(app.actions.first()),
                    (None, Some(_)) => app.actions.first(),
                    _ => None,
                };
                let url = match (act, q) {
                    (Some(x), Some(q)) => x.url.replace("{q}", &net::enc(q.trim_start_matches('@'))),
                    _ => app.url.clone(),
                };
                // A message to put in the chat ("send Mom a WhatsApp saying..."): the user still presses send.
                let text = arg_str(a, "text").map(str::trim).filter(|x| !x.is_empty());
                let url = match (act, q, text) {
                    (Some(x), Some(_), Some(text)) if x.takes.as_deref() == Some("phone") => format!("{url}?text={}", net::enc(text)),
                    _ => url,
                };
                let mut r = Self::launch(&app, url);
                if act.is_some_and(|x| x.takes.as_deref() == Some("phone")) && q.is_some() && text.is_some() {
                    r["hint"] = json!(format!("Your message to {} is ready in WhatsApp. Press send there.", arg_str(a, "who").or(q).unwrap_or("them")));
                    return Ok((r, false));
                }
                if let (Some(x), Some(_)) = (act, q) {
                    if let Some(h) = &x.hint { r["hint"] = json!(h.replace("{name}", arg_str(a, "who").or(q).unwrap_or(""))) }
                }
                (r, false)
            }
            // Add an app that isn't in the catalog: a manifest link, or just a name and address.
            "add" => {
                let app = match arg_str(a, "manifest").map(str::trim).filter(|m| !m.is_empty()) {
                    Some(link) => {
                        if !web(link) { return Err("The manifest link must start with https:// or http://".into()) }
                        let v = net::get_json(link)?;
                        check(serde_json::from_value(v).map_err(|e| format!("That isn't a Joy app manifest ({e})"))?)?
                    }
                    None => {
                        let url = arg_str(a, "url").map(str::trim).filter(|u| !u.is_empty()).ok_or("Enter the app's web address")?;
                        let url = if web(url) { url.to_string() } else { format!("https://{url}") };
                        let name = arg_str(a, "name").map(str::trim).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| crate::browser::host(&url));
                        check(StoreApp { name, url, about: "Added by you".into(), category: "Yours".into(), ..Default::default() })?
                    }
                };
                let name = app.name.clone();
                self.installed.retain(|x| x.id != app.id);
                self.installed.push(app);
                (json!({ "installed": name }), true)
            }
            // Use another catalog as well (empty to stop).
            "source" => {
                let url = arg_str(a, "url").map(str::trim).unwrap_or("");
                if url.is_empty() { self.source = None; self.remote.clear(); self.error = None; return Ok((json!({ "source": null }), true)) }
                if !web(url) { return Err("The catalog link must start with https:// or http://".into()) }
                self.source = Some(url.to_string());
                let n = self.refresh()?;
                (json!({ "source": url, "apps": n }), true)
            }
            // The owner's own apps, as their PC lists them now. Installed copies follow a changed address.
            "sync" => {
                let list = a.get("apps").cloned().unwrap_or(Value::Null);
                let mine: Vec<StoreApp> = serde_json::from_value::<Vec<StoreApp>>(list).map_err(|e| format!("That isn't a list of Joy apps ({e})"))?
                    .into_iter().filter_map(|x| check(x).ok()).take(200)
                    .map(|mut x| { x.category = MINE.into(); x }).collect();
                for i in self.installed.iter_mut() {
                    if let Some(n) = mine.iter().find(|n| n.id == i.id) { *i = n.clone() }
                }
                let changed = mine != self.mine;
                self.mine = mine;
                (json!({ "apps": self.mine.len() }), changed)
            }
            "refresh" => { let n = self.refresh()?; (json!({ "apps": n }), true) }
            "back" => (json!({}), false),
            m => return Err(format!("The Joy Store can't '{m}'")),
        })
    }

    fn refresh(&mut self) -> Result<usize, String> {
        let Some(url) = self.source.clone() else { return Ok(0) };
        let r = net::get_json(&url).and_then(|v| {
            let list = v.get("apps").cloned().unwrap_or(v);
            serde_json::from_value::<Vec<StoreApp>>(list).map_err(|e| format!("That catalog isn't a list of Joy apps ({e})"))
        });
        match r {
            Ok(list) => { self.remote = list.into_iter().filter_map(|a| check(a).ok()).take(200).collect(); self.error = None; Ok(self.remote.len()) }
            Err(e) => { self.error = Some(e.clone()); Err(e) }
        }
    }

    pub fn view(&self) -> StoreView {
        StoreView {
            installed: self.installed.iter().map(|a| self.row(a)).collect(),
            catalog: self.all().into_iter().filter(|a| !self.is_installed(&a.id)).map(|a| self.row(a)).collect(),
            source: self.source.clone(), error: self.error.clone(),
        }
    }
}

/// Category of apps that come from the owner's JoyCreate.
pub const MINE: &str = "Made in JoyCreate";

static BUILTIN: std::sync::OnceLock<Vec<StoreApp>> = std::sync::OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_launch_and_actions() {
        let mut s = Store::default();
        assert!(s.is_installed("telegram") && s.is_installed("whatsapp"), "Telegram and WhatsApp come installed");
        assert_eq!(s.handle("run", &json!({ "app": "whatsapp", "q": "15550100" })).unwrap().0["launch"], "https://wa.me/15550100");
        assert_eq!(s.handle("run", &json!({ "app": "whatsapp", "q": "15550100", "text": "on my way" })).unwrap().0["launch"], "https://wa.me/15550100?text=on%20my%20way");
        assert_eq!(s.handle("launch", &json!({ "app": "Telegram" })).unwrap().0["package"], "org.telegram.messenger");
        assert_eq!(s.handle("run", &json!({ "app": "telegram", "q": "@durov" })).unwrap().0["launch"], "https://t.me/durov");
        s.handle("install", &json!({ "name": "wikipedia" })).unwrap();
        assert_eq!(s.handle("run", &json!({ "app": "wikipedia", "q": "pine phone" })).unwrap().0["launch"], "https://en.m.wikipedia.org/wiki/Special:Search?search=pine%20phone");
        s.handle("add", &json!({ "name": "My Shop", "url": "shop.example.com" })).unwrap();
        assert_eq!(s.tiles().len(), 4);
        assert_eq!(s.tiles()[3].id, "my-shop");
        s.handle("remove", &json!({ "id": "my-shop" })).unwrap();
        assert!(s.handle("launch", &json!({ "app": "nope" })).is_err());
        assert!(check(StoreApp { name: "Bad".into(), url: "javascript:alert(1)".into(), ..Default::default() }).is_err());
        assert!(s.view().catalog.iter().all(|r| !r.installed));
        // Apps from the owner's JoyCreate lead the catalog and installed copies follow a new address.
        s.handle("sync", &json!({ "apps": [{ "id": "jc-flowers", "name": "Flower Bar", "url": "http://192.168.1.34:33110/apps/abc/" }, { "id": "bad", "name": "Bad", "url": "javascript:1" }] })).unwrap();
        assert_eq!(s.view().catalog[0].category, MINE);
        assert_eq!(s.mine.len(), 1);
        s.handle("install", &json!({ "id": "jc-flowers" })).unwrap();
        s.handle("sync", &json!({ "apps": [{ "id": "jc-flowers", "name": "Flower Bar", "url": "http://192.168.1.34:33110/apps/xyz/" }] })).unwrap();
        assert_eq!(s.handle("launch", &json!({ "app": "flower bar" })).unwrap().0["launch"], "http://192.168.1.34:33110/apps/xyz/");
    }
}
