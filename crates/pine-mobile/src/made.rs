//! Made by you: small apps Joy writes when the owner asks ("make me an app that tracks
//! my flower orders"), changed by asking again ("make the buttons bigger"), and passed
//! to a friend who has Joy as a code they paste in.
//!
//! An app is one page of HTML written by the AI on the owner's PC. It is shown closed
//! off from the rest of the phone: no internet, no files, nothing of Joy's. All it can
//! keep is its own data, through `joy.save` and `joy.load`.

use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub id: String,
    pub name: String,
    /// What the owner asked for, and each change since.
    pub about: String,
    pub html: String,
    /// The page before the last change, for Undo.
    #[serde(default)] pub prev: Option<String>,
    /// What the app keeps (JSON text it saved itself).
    #[serde(default)] pub data: String,
    /// Came from someone else's Joy.
    #[serde(default)] pub friend: bool,
}

/// The most an app may keep, and the longest page taken from a friend.
pub const MOST_DATA: usize = 500_000;
const MOST_PAGE: usize = 400_000;
const CODE: &str = "joyapp:";

const RULES: &str = "Rules for the page:\n\
- One complete HTML document with its CSS and JavaScript inside it. No outside files, fonts, images or scripts, and no network requests: the app runs with no internet.\n\
- It runs on a phone, about 390 px wide: large text (16 px or more), big buttons that are easy to tap (at least 48 px tall), one column, dark background (#10141c) with light text, rounded cards.\n\
- Plain words on every button and label. No sign-in, no settings screen, no placeholder or sample data.\n\
- To keep what the owner enters, use only this: `const data = await joy.load()` at start (it gives null the first time) and `joy.save(data)` after every change. `data` is any JSON value. Do not use localStorage, cookies, alert, confirm or prompt.\n\
- Put the app's short name (two or three words) in <title>.\n\
Answer with the HTML document only: no explanation, no code fences.";

fn dir() -> std::path::PathBuf { pine_core::runtime_dir().join("made") }
fn id_ok(id: &str) -> bool { !id.is_empty() && id.len() <= 48 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') }

pub fn list() -> Vec<Made> {
    let mut all: Vec<Made> = std::fs::read_dir(dir()).into_iter().flatten().flatten()
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()).filter(|m: &Made| id_ok(&m.id)).collect();
    all.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    all
}

pub fn get(id: &str) -> Option<Made> {
    if !id_ok(id) { return None }
    serde_json::from_slice(&std::fs::read(dir().join(format!("{id}.json"))).ok()?).ok()
}

pub fn save(m: &Made) -> Result<(), String> {
    if !id_ok(&m.id) { return Err("That app has no proper name.".into()) }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(dir().join(format!("{}.json", m.id)), serde_json::to_vec(m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub fn remove(id: &str) { if id_ok(id) { let _ = std::fs::remove_file(dir().join(format!("{id}.json"))); } }

/// The app by the name the owner uses for it ("my flower orders app").
pub fn named(name: &str) -> Option<Made> {
    let want = name.to_lowercase();
    let want = want.trim().trim_start_matches("my ").trim_end_matches(" app").trim();
    list().into_iter().find(|m| m.name.to_lowercase() == want).or_else(|| list().into_iter().find(|m| !want.is_empty() && m.name.to_lowercase().contains(want)))
}

/// The HTML document in what the AI wrote (it may wrap it in a code fence or a sentence).
pub fn page(text: &str) -> Option<String> {
    let l = text.to_lowercase();
    let start = l.find("<!doctype html").or_else(|| l.find("<html"))?;
    let end = l.rfind("</html>")? + "</html>".len();
    (end > start).then(|| text[start..end].to_string())
}

fn title(html: &str) -> Option<String> {
    let l = html.to_lowercase();
    let (a, b) = (l.find("<title>")? + 7, l.find("</title>")?);
    let t: String = html.get(a..b)?.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.chars().filter(|c| c.is_alphanumeric() || " '&-".contains(*c)).take(28).collect();
    (!t.trim().is_empty()).then(|| t.trim().to_string())
}

fn new_id(name: &str) -> String {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug: String = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(30).collect();
    let slug = if slug.is_empty() { "app".to_string() } else { slug };
    (1..).map(|n| if n == 1 { slug.clone() } else { format!("{slug}-{n}") }).find(|id| get(id).is_none()).unwrap()
}

/// Builds the app the owner asked for. `write` is the AI on their PC (system words, request).
pub fn make(about: &str, write: impl Fn(&str, &str) -> Result<String, String>) -> Result<Made, String> {
    let system = format!("You build small phone apps for the owner of a phone. Write the one app they ask for, complete and working, as a single web page.\n{RULES}");
    let html = page(&write(&system, about)?).ok_or("The AI on your PC answered, but not with an app I can use. Ask me once more.")?;
    let name = title(&html).unwrap_or_else(|| "My app".into());
    let m = Made { id: new_id(&name), name, about: about.to_string(), html, prev: None, data: String::new(), friend: false };
    save(&m)?;
    Ok(m)
}

/// Changes an app the way the owner said. What it keeps stays; the page before is kept for Undo.
pub fn change(m: &mut Made, what: &str, write: impl Fn(&str, &str) -> Result<String, String>) -> Result<(), String> {
    let system = format!("You change a small phone app for its owner. You get the app's page and the change they asked for. Make that change and nothing else: keep everything that works, and keep the shape of the saved data so nothing the owner entered is lost.\n{RULES}");
    let html = page(&write(&system, &format!("The change: {what}\n\nThe app now:\n{}", m.html))?).ok_or("The AI on your PC answered, but not with a page I can use. Ask me once more.")?;
    m.prev = Some(std::mem::replace(&mut m.html, html));
    m.about = format!("{}\nThen: {what}", m.about).chars().take(2000).collect();
    if let Some(t) = title(&m.html) { m.name = t }
    save(m)
}

/// Puts back the page from before the last change.
pub fn undo(m: &mut Made) -> Result<(), String> {
    let prev = m.prev.take().ok_or("There's no earlier version of this app.")?;
    m.html = prev;
    if let Some(t) = title(&m.html) { m.name = t }
    save(m)
}

/// The page as it is shown: no internet, and `joy.load` / `joy.save` to the phone.
pub fn frame(m: &Made) -> String {
    let head = format!("<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<script>(function(){{var got=false,data=null,wait=[];window.joy={{load:function(){{return new Promise(function(r){{if(got)r(data);else wait.push(r)}})}},\
save:function(d){{data=d;parent.postMessage({{joyApp:{id},save:JSON.stringify(d===undefined?null:d)}},'*')}}}};\
addEventListener('message',function(e){{if(e.source!==parent||!e.data||typeof e.data.joyData!=='string'||got)return;try{{data=JSON.parse(e.data.joyData||'null')}}catch(_){{data=null}}got=true;wait.splice(0).forEach(function(r){{r(data)}})}});\
parent.postMessage({{joyApp:{id},ready:true}},'*')}})();</script>", id = json!(m.id));
    let l = m.html.to_lowercase();
    match l.find("<head>") {
        Some(i) => format!("{}{head}{}", &m.html[..i + 6], &m.html[i + 6..]),
        None => format!("<!doctype html>{head}{}", m.html),
    }
}

/// The app as a code to send to a friend who has Joy: the page, not what the owner entered.
pub fn code(m: &Made) -> String {
    let body = json!({ "name": m.name, "about": m.about.lines().next().unwrap_or(""), "html": m.html }).to_string();
    format!("{CODE}{}", pine_apps::b64::encode(body.as_bytes()))
}

/// An app in something pasted into Joy. Not saved: the owner is asked first.
pub fn from_code(text: &str) -> Option<Made> {
    let rest = &text[text.find(CODE)? + CODE.len()..];
    let b64: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || "+/=-_".contains(*c)).collect();
    let v: serde_json::Value = serde_json::from_slice(&pine_apps::b64::decode(&b64)?).ok()?;
    let html = page(v["html"].as_str()?)?;
    if html.len() > MOST_PAGE { return None }
    let name: String = v["name"].as_str().unwrap_or("").chars().filter(|c| c.is_alphanumeric() || " '&-".contains(*c)).take(28).collect();
    let name = if name.trim().is_empty() { title(&html).unwrap_or_else(|| "A friend's app".into()) } else { name.trim().to_string() };
    Some(Made { id: new_id(&name), name, about: v["about"].as_str().unwrap_or("").chars().take(300).collect(), html, prev: None, data: String::new(), friend: true })
}

/// A skill as a code for a friend, and back: the words that start it and what Joy does.
pub fn skill_code(words: &str, what: &str) -> String {
    format!("joyskill:{}", pine_apps::b64::encode(json!({ "say": words, "do": what }).to_string().as_bytes()))
}
pub fn skill_from_code(text: &str) -> Option<(String, String)> {
    let rest = &text[text.find("joyskill:")? + 9..];
    let b64: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || "+/=-_".contains(*c)).collect();
    let v: serde_json::Value = serde_json::from_slice(&pine_apps::b64::decode(&b64)?).ok()?;
    let clean = |s: &str, n: usize| s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect::<String>();
    let (say, what) = (clean(v["say"].as_str()?, 60), clean(v["do"].as_str()?, 600));
    (!say.is_empty() && !what.is_empty()).then_some((say, what))
}

/// "Keep that as a skill called heading home": the words the owner wants to say for it.
pub fn keep_as(text: &str) -> Option<String> {
    let l = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let starts = ["keep that as a skill", "keep this as a skill", "save that as a skill", "save this as a skill", "remember that as a skill", "remember how to do that", "make that a skill", "turn that into a skill"];
    let rest = starts.iter().find_map(|s| l.strip_prefix(s))?;
    let rest = rest.trim().trim_start_matches("called ").trim_start_matches("named ").trim_start_matches("as ").trim_start_matches("when i say ").trim();
    Some(rest.trim_matches('"').trim_matches('\'').trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<!DOCTYPE html><html><head><title>Flower Orders</title></head><body><button>Add order</button></body></html>";

    #[test]
    fn knows_when_an_app_is_asked_for() {
        assert_eq!(keep_as("Keep that as a skill called Heading home.").as_deref(), Some("heading home"));
        assert_eq!(keep_as("save this as a skill").as_deref(), Some(""));
        assert!(keep_as("keep the change").is_none());
    }

    #[test]
    fn takes_the_page_out_of_what_the_ai_wrote() {
        assert_eq!(page(&format!("Here you go:\n```html\n{PAGE}\n```\nEnjoy!")).as_deref(), Some(PAGE));
        assert!(page("Sorry, I can't do that.").is_none());
        assert_eq!(title(PAGE).as_deref(), Some("Flower Orders"));
    }

    #[test]
    fn the_page_is_shown_closed_off() {
        let m = Made { id: "flower-orders".into(), name: "Flower Orders".into(), about: String::new(), html: PAGE.into(), prev: None, data: String::new(), friend: false };
        let f = frame(&m);
        let (csp, body) = (f.find("default-src 'none'").unwrap(), f.find("<button>").unwrap());
        assert!(csp < body && f.find("window.joy=").unwrap() < body, "the lock and joy.save come before the app's own code");
        assert!(f.contains("joyApp:\"flower-orders\""));
    }

    #[test]
    fn an_app_and_a_skill_go_to_a_friend_as_a_code() {
        let m = Made { id: "flower-orders".into(), name: "Flower Orders".into(), about: "Make me an app that tracks my flower orders".into(), html: PAGE.into(), prev: None, data: "{\"orders\":[\"private\"]}".into(), friend: false };
        let code = code(&m);
        assert!(!String::from_utf8_lossy(&pine_apps::b64::decode(&code[7..]).unwrap()).contains("private"), "what the owner entered stays home");
        let got = from_code(&format!("Try my app! {code} (paste it into Joy)")).unwrap();
        assert!(got.friend && got.name == "Flower Orders" && got.html == PAGE && got.data.is_empty());
        assert!(from_code("joyapp:not-a-real-code").is_none());
        let s = skill_code("heading home", "Text Mom I'm on my way and start directions home.");
        assert_eq!(skill_from_code(&format!("here: {s}")), Some(("heading home".into(), "Text Mom I'm on my way and start directions home.".into())));
    }
}
