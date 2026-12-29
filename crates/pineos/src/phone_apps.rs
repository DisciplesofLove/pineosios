//! Any app the owner wants on Joy: TikTok, Instagram, Google's apps, games.
//!
//! The Joy Store's catalog knows a few apps by name; everything else is
//! whatever the phone has. This file joins the two for `store.launch` and
//! `store.install`: open the phone's own app when it is there, and when it
//! isn't, open its page in the phone's app store.
//!
//! - Android and iPhone: the phone app answers `apps.list`, `apps.open` and
//!   `intent.store` (AndroidPlatform.kt, IOSApps.swift).
//! - PinePhone: Android apps run in Waydroid, set up once with
//!   `android-apps.sh`. Waydroid writes a `waydroid.<package>.desktop` file
//!   for each app, which lists them without waking Android.
use pine_apps::market::{Store, StoreApp};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Tile and app ids for apps that are only on the phone, not in the Joy Store.
const ID: &str = "android:";

#[derive(Debug, Clone, PartialEq)]
pub struct App { pub name: String, pub package: String,
    /// Its icon's file, where the phone keeps one.
    pub icon: String }

/// Where the phone's apps come from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place { Android, Ios, Waydroid }

fn place(backend: &str) -> Option<Place> {
    if let Some(p) = pine_hal::host::installed() {
        return match p.name() { "android" => Some(Place::Android), "ios" => Some(Place::Ios), _ => None };
    }
    if backend == "sim" || !waydroid_ready() { return None }
    Some(Place::Waydroid)
}

impl Place {
    fn store(self) -> &'static str { if self == Place::Ios { "the App Store" } else { "Google Play" } }

    fn list(self) -> Vec<App> {
        if self == Place::Waydroid { return waydroid_apps(&desktop_dir()) }
        let v = pine_hal::host::installed().and_then(|p| p.call("apps.list", json!({})).ok()).unwrap_or(Value::Null);
        v.as_array().into_iter().flatten()
            .filter_map(|a| Some(App { name: a["name"].as_str()?.into(), package: a["package"].as_str()?.into(), icon: String::new() })).collect()
    }

    fn open(self, package: &str) -> Result<(), String> {
        if self == Place::Waydroid { return waydroid(&["app", "launch", package]) }
        pine_hal::host::installed().ok_or("No phone")?.call("apps.open", json!({ "package": package })).map(drop)
    }

    /// The app store, on this app. Installing stays the owner's tap.
    fn get(self, name: &str, package: Option<&str>) -> Result<(), String> {
        if self == Place::Waydroid {
            let link = match package { Some(p) => format!("market://details?id={p}"), None => format!("market://search?q={}&c=apps", pine_apps::net::enc(name)) };
            return waydroid(&["app", "intent", "android.intent.action.VIEW", &link]);
        }
        pine_hal::host::installed().ok_or("No phone")?.call("intent.store", json!({ "query": name, "package": package })).map(drop)
    }
}

/// The phone's own copy of a Joy Store app: by package, or by name where
/// packages differ (iPhone, or an app published under more than one).
fn on_phone<'a>(apps: &'a [App], a: &StoreApp) -> Option<&'a App> {
    let pkg = a.android.as_deref()?;
    apps.iter().find(|x| x.package == pkg).or_else(|| apps.iter().find(|x| x.name.eq_ignore_ascii_case(&a.name)))
}

/// An app on the phone by name: the exact name, then one that starts with it, then one with that word in it.
fn by_name<'a>(apps: &'a [App], want: &str) -> Option<&'a App> {
    let w = clean(want);
    if w.is_empty() { return None }
    apps.iter().find(|a| a.name.to_lowercase() == w).or_else(|| {
        if w.chars().count() < 3 { return None }
        apps.iter().find(|a| a.name.to_lowercase().starts_with(&w))
            .or_else(|| apps.iter().find(|a| a.name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|p| p == w)))
    })
}

fn clean(name: &str) -> String {
    let n = name.trim().to_lowercase();
    n.strip_prefix("the ").unwrap_or(&n).trim_end_matches(" app").trim().to_string()
}

/// Google won't sign people in inside another app's web view, which is what
/// the Android browser is, so its apps go to Google Play instead of the web.
/// YouTube is fine without signing in.
fn web_wont_do(p: Place, a: &StoreApp) -> bool {
    p == Place::Android && a.id != "youtube" && a.android.as_deref().is_some_and(|x| x.starts_with("com.google."))
}

fn arg<'a>(a: &'a Value, k: &str) -> Option<&'a str> { a.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) }

fn sent_to_store(p: Place, name: &str, package: Option<&str>) -> Result<Value, String> {
    p.get(name, package)?;
    let hint = if p == Place::Ios { format!("I can't see {name} on this iPhone. Here it is in the App Store: tap Open if you have it, or Get.") }
        else { format!("{name} isn't on this phone yet. Here it is in {}. Tap Install there, then ask me to open it.", p.store()) };
    Ok(json!({ "app": name, "opened": true, "in_store": true, "hint": hint }))
}

/// Before the Joy Store looks: `Some` when the phone itself answers.
pub fn before(store: &Store, method: &str, a: &Value, backend: &str) -> Result<Option<Value>, String> {
    let opening = matches!(method, "launch" | "open");
    if !(opening || method == "install") { return Ok(None) }
    if arg(a, "q").or_else(|| arg(a, "query")).or_else(|| arg(a, "action")).is_some() { return Ok(None) }
    let Some(p) = place(backend) else { return Ok(None) };
    let opened = |x: &App| p.open(&x.package).map(|_| Some(json!({ "app": x.name, "package": x.package, "opened": true })));
    if let Some(pkg) = arg(a, "id").and_then(|i| i.strip_prefix(ID)) {
        let app = p.list().into_iter().find(|x| x.package == pkg).ok_or("That app isn't on this phone any more.")?;
        return opened(&app);
    }
    let apps = p.list();
    let Some(who) = arg(a, "id").or_else(|| arg(a, "app")).or_else(|| arg(a, "name")) else { return Ok(None) };
    let known = store.find(who);
    if opening {
        // Said by name, the phone's own app of exactly that name wins (Google Maps is "Maps" on Android).
        if arg(a, "id").is_none() {
            if let Some(x) = apps.iter().find(|x| x.name.to_lowercase() == clean(who)) { return opened(x) }
        }
        if let Some(app) = known {
            if let Some(x) = on_phone(&apps, app) { return opened(x) }
            if web_wont_do(p, app) { return sent_to_store(p, &app.name, app.android.as_deref()).map(Some) }
            return Ok(None); // its website, in the browser
        }
        if let Some(x) = by_name(&apps, who) { return opened(x) }
    } else if known.is_some() {
        return Ok(None); // the Joy Store adds the tile, then `after` opens the app store
    } else if let Some(x) = apps.iter().find(|x| x.name.to_lowercase() == clean(who)) {
        return Ok(Some(json!({ "installed": x.name, "already": true, "hint": format!("{} is already on this phone.", x.name) })));
    }
    sent_to_store(p, who, None).map(Some)
}

/// After the Joy Store answered: say when a website stood in for the app, and
/// open the app store for an app that was added but isn't on the phone.
pub fn after(store: &Store, method: &str, a: &Value, r: &mut Value, backend: &str) {
    if !matches!(method, "launch" | "open" | "install" | "tiles") { return }
    let Some(p) = place(backend) else { return };
    if method == "tiles" {
        // On the PinePhone, Android apps sit on the home screen next to the others (phones have their own drawer).
        if p != Place::Waydroid { return }
        let have: Vec<String> = store.installed.iter().filter_map(|x| x.android.clone()).collect();
        if let Some(list) = r.as_array_mut() {
            list.extend(p.list().into_iter().filter(|x| !have.contains(&x.package)).map(|x| json!(pine_apps::market::Tile {
                id: format!("{ID}{}", x.package), letter: x.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
                hue: pine_apps::contacts::hue(&x.package), name: x.name, package: x.package, site: String::new(), icon: x.icon })));
        }
        return;
    }
    let Some(app) = arg(a, "id").or_else(|| arg(a, "app")).or_else(|| arg(a, "name")).and_then(|w| store.find(w)) else { return };
    if app.android.is_none() || on_phone(&p.list(), app).is_some() { return }
    if method == "install" {
        // No app store on this phone: the tile opens the website, as before.
        if p.get(&app.name, app.android.as_deref()).is_ok() {
            r["hint"] = json!(format!("{} is on your Joy home screen. Tap {} in {} to finish.", app.name, if p == Place::Ios { "Get" } else { "Install" }, p.store()));
        }
    } else if r["hint"].is_null() && arg(a, "q").or_else(|| arg(a, "query")).is_none() {
        r["hint"] = json!(format!("{0} isn't on this phone yet, so I opened its website. Say \"install {0}\" to get the app.", app.name));
    }
}

// ---------------------------------------------------------------- Waydroid

fn waydroid_ready() -> bool {
    std::path::Path::new("/var/lib/waydroid/waydroid.cfg").exists()
        && std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("waydroid").exists()))
}

fn desktop_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("applications")
}

/// Apps from Waydroid's own menu files. Android's housekeeping apps are left out.
fn waydroid_apps(dir: &std::path::Path) -> Vec<App> {
    let mut v: Vec<App> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| {
        let file = f.file_name().into_string().ok()?;
        let package = file.strip_prefix("waydroid.")?.strip_suffix(".desktop")?.to_string();
        if package.starts_with("org.lineageos.") || package == "com.google.android.gms" || (package.starts_with("com.android.") && package != "com.android.vending") { return None }
        let text = std::fs::read_to_string(f.path()).ok()?;
        let name = text.lines().find_map(|l| l.strip_prefix("Name="))?.trim().to_string();
        let icon = text.lines().find_map(|l| l.strip_prefix("Icon=")).unwrap_or("").trim().to_string();
        (!name.is_empty()).then_some(App { name, package, icon })
    }).collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

/// Runs in the background: the first start of the day boots Android, and the command stays up with it.
fn waydroid(args: &[&str]) -> Result<(), String> {
    let mut child = Command::new("waydroid").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("Android apps didn't start: {e}"))?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(n: &str, p: &str) -> App { App { name: n.into(), package: p.into(), icon: String::new() } }

    #[test]
    fn finds_the_phones_copy() {
        let s = Store::default();
        let apps = [app("TikTok", "com.ss.android.ugc.trill"), app("Maps", "com.google.android.apps.maps"), app("Candy Crush Saga", "com.king.candycrushsaga")];
        assert_eq!(on_phone(&apps, s.find("tiktok").unwrap()).unwrap().package, "com.ss.android.ugc.trill", "same app, other package");
        assert_eq!(on_phone(&apps, s.find("google maps").unwrap()).unwrap().name, "Maps");
        assert!(on_phone(&apps, s.find("maps").unwrap()).is_none(), "OpenStreetMap has no phone app");
        assert_eq!(by_name(&apps, "the candy crush app").unwrap().package, "com.king.candycrushsaga");
        assert_eq!(by_name(&apps, "saga").unwrap().package, "com.king.candycrushsaga");
        assert!(by_name(&apps, "x").is_none() && by_name(&apps, "Duolingo").is_none());
    }

    #[test]
    fn reads_waydroids_menu_files() {
        let d = std::env::temp_dir().join(format!("pine-waydroid-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |p: &str, n: &str| std::fs::write(d.join(format!("waydroid.{p}.desktop")), format!("[Desktop Entry]\nType=Application\nName={n}\nExec=waydroid app launch {p}\nIcon=/icons/{p}.png\n[Desktop Action app-settings]\nIcon=/icons/com.android.settings.png\n")).unwrap();
        put("com.zhiliaoapp.musically", "TikTok"); put("com.android.vending", "Google Play Store"); put("com.android.settings", "Settings"); put("org.lineageos.jelly", "Browser");
        std::fs::write(d.join("firefox.desktop"), "Name=Firefox\n").unwrap();
        let got = waydroid_apps(&d);
        assert_eq!(got.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Google Play Store", "TikTok"]);
        assert_eq!((got[1].package.as_str(), got[1].icon.as_str()), ("com.zhiliaoapp.musically", "/icons/com.zhiliaoapp.musically.png"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
