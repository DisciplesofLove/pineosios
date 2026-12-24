//! Any app on the phone: the Joy Store opens the phone's own copy, and sends
//! the owner to the app store for one that isn't there yet.
use pine_hal::host::Platform;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Phone { log: Mutex<Vec<(String, Value)>> }

impl Platform for Phone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        if method != "apps.list" && method != "power.battery" { self.log.lock().unwrap().push((method.into(), args)) }
        Ok(match method {
            "apps.list" => json!([{ "name": "TikTok", "package": "com.zhiliaoapp.musically" }, { "name": "Maps", "package": "com.google.android.apps.maps" }, { "name": "Candy Crush Saga", "package": "com.king.candycrushsaga" }]),
            "power.battery" => json!({ "percent": 64, "charging": false }),
            _ => json!({ "opened": true }),
        })
    }
}

#[test]
fn opens_the_phones_app_or_its_store_page() {
    let dir = std::env::temp_dir().join(format!("pine-any-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let phone = Arc::new(Phone::default());
    let rt = pine_mobile::start(Some(phone.clone()), Some(dir));
    let call = |m: &str, p: Value| {
        phone.log.lock().unwrap().clear();
        let r = serde_json::to_value(rt.call("store", m, p)).unwrap()["result"].clone();
        let did = phone.log.lock().unwrap().iter().find(|(m, _)| ["apps.open", "intent.store", "browser.open"].contains(&m.as_str())).cloned();
        (r, did.map(|(m, a)| (m, a)).unwrap_or_default())
    };
    let hint = |r: &Value| r["hint"].as_str().unwrap_or("").to_string();

    // On the phone: opened, from the Joy Store or not.
    assert_eq!(call("launch", json!({ "id": "tiktok" })).1, ("apps.open".into(), json!({ "package": "com.zhiliaoapp.musically" })));
    assert_eq!(call("launch", json!({ "app": "candy crush" })).1, ("apps.open".into(), json!({ "package": "com.king.candycrushsaga" })));
    assert_eq!(call("launch", json!({ "app": "Google Maps" })).1.1["package"], "com.google.android.apps.maps");
    // OpenStreetMap's own tile still opens OpenStreetMap.
    assert_eq!(call("launch", json!({ "id": "maps" })).1.0, "browser.open");

    // Not on the phone: the website, and how to get the app. Google's need the app to sign in.
    let (r, did) = call("launch", json!({ "app": "instagram" }));
    assert_eq!(did.0, "browser.open");
    assert!(hint(&r).contains("install Instagram"), "{r}");
    let (r, did) = call("launch", json!({ "app": "gmail" }));
    assert_eq!(did, ("intent.store".into(), json!({ "query": "Gmail", "package": "com.google.android.gm" })));
    assert!(hint(&r).contains("Google Play"), "{r}");
    // Never heard of it: the app store finds it.
    let (r, did) = call("launch", json!({ "app": "Duolingo" }));
    assert_eq!((did.0.as_str(), did.1["query"].as_str()), ("intent.store", Some("Duolingo")));
    assert!(hint(&r).contains("Tap Install"), "{r}");

    // Get: a tile on Joy's home screen, and Google Play for the app itself.
    let (r, did) = call("install", json!({ "id": "facebook" }));
    assert_eq!(r["installed"], "Facebook");
    assert_eq!(did, ("intent.store".into(), json!({ "query": "Facebook", "package": "com.facebook.katana" })));
    let (r, did) = call("install", json!({ "id": "tiktok" }));
    assert_eq!((r["installed"].as_str(), did.0.as_str()), (Some("TikTok"), ""), "already on the phone: only the tile");
    // Doing something inside an app is still a link.
    let (_, did) = call("run", json!({ "app": "tiktok", "q": "easy dinners" }));
    assert_eq!((did.0.as_str(), did.1["url"].as_str()), ("browser.open", Some("https://www.tiktok.com/search?q=easy%20dinners")));

    // The same from the chat, typed.
    phone.log.lock().unwrap().clear();
    rt.ui_action(&json!({ "type": "ask", "text": "install Instagram" }).to_string());
    assert!(phone.log.lock().unwrap().iter().any(|(m, a)| m == "intent.store" && a["package"] == "com.instagram.android"), "{:?}", phone.log.lock().unwrap());
}
