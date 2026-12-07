//! Page Layout: flyers, posters and brochures on the phone. The phone side
//! of JoyCreate's Page Layout studio (DesignCraft).
//!
//! Opens .designcraft files from Documents and Downloads and shows every
//! page as DesignCraft lays it out (shapes, colors, text, pictures). Tap a
//! text frame to change its words; every change is saved at once into the
//! same file, and Undo steps back. Joy reads and changes the words through
//! the same methods; the layout itself is changed on the PC.
use crate::designcraft::{Design, Page};
use crate::writer::{human, import_picked, mtime, safe_stem, FOLDERS};
use crate::{arg_str, arg_u64, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LayoutRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EditView { pub story: u64, pub text: String, pub page: usize }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenLayout {
    pub path: String,
    pub name: String,
    pub pages: Vec<Page>,
    pub editing: Option<EditView>,
    pub can_undo: bool,
    pub ver: u64,
    pub saved: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LayoutView { pub query: String, pub files: Vec<LayoutRow>, pub open: Option<OpenLayout>, pub error: Option<String> }

struct Open { rel: String, design: Design, undo: Vec<Value>, editing: Option<(u64, usize)>, ver: u64, saved: i64 }

impl std::fmt::Debug for Open {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("Open").field("rel", &self.rel).finish() }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Layout {
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    open: Option<Open>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

pub fn is_layout(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("designcraft")) }

impl Layout {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }
    pub fn inner(&self) -> bool { self.open.is_some() }

    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() { if let Component::Normal(s) = c { p.push(s) } }
        p
    }
    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default() }

    pub fn files(&self) -> Vec<(PathBuf, std::fs::Metadata)> {
        let mut out = Vec::new();
        for f in FOLDERS {
            let Ok(rd) = std::fs::read_dir(self.inside(f)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(m) = e.metadata() else { continue };
                if m.is_file() && !e.file_name().to_string_lossy().starts_with('.') && is_layout(&p) { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() && is_layout(&full) { return Ok(self.rel(&full)) }
            return Err(format!("There's no page layout at {p}"));
        }
        let q = match arg_str(a, "query").or_else(|| arg_str(a, "name")) { Some(q) if !q.trim().is_empty() => q.trim().trim_end_matches(".designcraft").to_lowercase(), _ => {
            return self.open.as_ref().map(|o| o.rel.clone()).ok_or_else(|| "Which page layout?".to_string())
        } };
        let files = self.files();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        files.iter().find(|(p, _)| stem(p) == q)
            .or_else(|| files.iter().find(|(p, _)| stem(p).contains(&q)))
            .map(|(p, _)| self.rel(p))
            .ok_or_else(|| format!("No page layout called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) -> Result<(), String> {
        if self.open.as_ref().is_some_and(|o| o.rel == rel) { return Ok(()) }
        let design = Design::open(&self.inside(rel))?;
        self.open = Some(Open { rel: rel.to_string(), design, undo: Vec::new(), editing: None, ver: 0, saved: 0 });
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
        Ok(())
    }

    fn cur(&mut self) -> Result<&mut Open, String> { self.open.as_mut().ok_or_else(|| "No page layout is open. Open one first.".to_string()) }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        self.error = None;
        let r = self.handle_inner(method, a);
        if let Err(e) = &r { if a.get("ui") == Some(&json!(true)) { self.error = Some(e.clone()) } }
        r
    }

    fn handle_inner(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        // Joy names the file: open it first.
        if matches!(method, "read" | "set") && (arg_str(a, "path").is_some() || arg_str(a, "query").is_some_and(|q| !q.trim().is_empty())) {
            let rel = self.find(a)?;
            self.open_rel(&rel)?;
        }
        Ok(match method {
            "list" | "find" => {
                let q = arg_str(a, "query").unwrap_or("").trim().to_lowercase();
                if method == "find" { self.query = q.clone() }
                let v: Vec<Value> = self.files().into_iter()
                    .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                    .take(30).map(|(p, m)| json!({ "path": self.rel(&p), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "when": say_when(mtime(&m)) })).collect();
                (json!(v), false)
            }
            "open" => {
                let rel = self.find(a)?;
                self.open = None;
                self.open_rel(&rel)?;
                let o = self.open.as_ref().expect("open");
                (json!({ "path": rel, "name": Path::new(&rel).file_stem().map(|n| n.to_string_lossy().into_owned()), "pages": o.design.pages().len() }), true)
            }
            "back" | "close" => {
                if self.open.as_ref().is_some_and(|o| o.editing.is_some()) { self.cur()?.editing = None } else { self.open = None }
                (json!({}), false)
            }
            "read" => {
                let o = self.open.as_ref().ok_or("No page layout is open")?;
                let mut out = String::new();
                for (n, p) in o.design.pages().iter().enumerate() {
                    out.push_str(&format!("Page {}:\n", n + 1));
                    for it in p.items.iter().filter(|i| !i.paras.is_empty()) {
                        let t: Vec<String> = it.paras.iter().map(|p| p.runs.iter().map(|r| r.t.as_str()).collect()).collect();
                        out.push_str(&format!("  [text {}] {}\n", it.story.unwrap_or(0), t.join("\n           ")));
                    }
                }
                (json!({ "path": o.rel, "text": out }), false)
            }
            "edit" => {
                let story = arg_u64(a, "story").ok_or("Which text?")?;
                let page = arg_u64(a, "page").unwrap_or(0) as usize;
                let o = self.cur()?;
                if !o.design.stories().iter().any(|s| s.0 == story) { return Err("There's no such text on this page".into()) }
                o.editing = Some((story, page));
                (json!({}), false)
            }
            "cancel" => { self.cur()?.editing = None; (json!({}), false) }
            "set" => {
                let text = arg_str(a, "text").ok_or("missing 'text'")?.replace("\r\n", "\n");
                let root = self.root.clone();
                let o = self.cur()?;
                let story = arg_u64(a, "story").or(o.editing.map(|e| e.0)).ok_or("Which text? (see layout.read)")?;
                let before = o.design.doc.clone();
                o.design.set_story(story, text.trim_end_matches('\n'))?;
                o.undo.push(before);
                if o.undo.len() > 30 { o.undo.remove(0); }
                o.editing = None;
                o.ver += 1;
                o.design.save(&root.join(&o.rel))?;
                o.saved = now_ms();
                (json!({ "story": story }), false)
            }
            "undo" => {
                let root = self.root.clone();
                let o = self.cur()?;
                o.design.doc = o.undo.pop().ok_or("Nothing to undo")?;
                o.editing = None;
                o.ver += 1;
                o.design.save(&root.join(&o.rel))?;
                o.saved = now_ms();
                (json!({}), false)
            }
            // A placed picture's bytes, for the screen.
            "image" => {
                let o = self.open.as_ref().ok_or("No page layout is open")?;
                let id = arg_u64(a, "asset").ok_or("missing 'asset'")?;
                let (b, mime) = o.design.asset(id).ok_or("That picture isn't in the file")?;
                if b.len() > 12 << 20 { return Err("That picture is too big to show".into()) }
                (json!({ "b64": crate::pdf::base64(&b), "mime": mime }), false)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.open.as_ref().is_some_and(|o| o.rel == rel) { self.open = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked(&self.root, a, is_layout)?;
                self.open = None;
                self.open_rel(&rel)?;
                (json!({ "open": "layout", "path": rel }), true)
            }
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Layout.designcraft").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                if !is_layout(Path::new(&name)) { return Err("Page Layout opens .designcraft files".into()) }
                let bytes = crate::net::get_bytes(url)?;
                let stem = safe_stem(&Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Layout".into()));
                let dir = self.inside("Documents");
                let _ = std::fs::create_dir_all(&dir);
                let mut path = dir.join(format!("{stem}.designcraft"));
                let mut n = 2;
                while path.exists() && std::fs::read(&path).map_or(true, |b| b != bytes) { path = dir.join(format!("{stem} ({n}).designcraft")); n += 1 }
                if !path.exists() { std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.open = None;
                self.open_rel(&rel)?;
                (json!({ "open": "layout", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.open.as_ref().ok_or("Open a page layout first")?;
                (json!({ "ask": format!("In my page layout \"{}\" (Page Layout / DesignCraft, path {}): {req}", Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), o.rel) }), false)
            }
            m => return Err(format!("Page Layout can't '{m}'")),
        })
    }

    pub fn view(&self) -> LayoutView {
        let open = self.open.as_ref().map(|o| {
            let stories = o.design.stories();
            OpenLayout {
                path: o.rel.clone(),
                name: Path::new(&o.rel).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                pages: o.design.pages(),
                editing: o.editing.and_then(|(s, page)| stories.iter().find(|x| x.0 == s).map(|x| EditView { story: s, text: x.1.clone(), page })),
                can_undo: !o.undo.is_empty(), ver: o.ver,
                saved: if o.saved > 0 { format!("Saved {}", say_when(o.saved)) } else { String::new() },
            }
        });
        let q = self.query.clone();
        let files = if open.is_some() { vec![] } else {
            self.files().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(50)
                .map(|(p, m)| {
                    let rel = self.rel(&p);
                    LayoutRow { name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(), when: say_when(mtime(&m)), size: human(m.len()), path: rel }
                }).collect()
        };
        LayoutView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_edit_undo_and_read() {
        let d = std::env::temp_dir().join(format!("pine-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Downloads")).unwrap();
        std::fs::write(d.join("Downloads/Garden sale.designcraft"), Design::sample(&["Garden sale\nSaturday at 9"])).unwrap();
        std::fs::write(d.join("Downloads/notes.txt"), "x").unwrap();
        let mut l = Layout::default();
        l.set_root(d.clone());
        assert_eq!(l.view().files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Garden sale"]);
        assert_eq!(l.handle("open", &json!({ "query": "garden" })).unwrap().0["pages"], 1);
        let v = l.view().open.unwrap();
        let story = v.pages[0].items.iter().find_map(|i| i.story).unwrap();
        l.handle("edit", &json!({ "story": story })).unwrap();
        assert_eq!(l.view().open.unwrap().editing.unwrap().text, "Garden sale\nSaturday at 9");
        l.handle("set", &json!({ "text": "Garden sale\nSunday at 10" })).unwrap();
        assert!(l.view().open.unwrap().editing.is_none());
        // Saved at once: the file on disk says the same.
        let again = Design::open(&d.join("Downloads/Garden sale.designcraft")).unwrap();
        assert_eq!(again.doc["stories"][story.to_string()]["text"], "Garden sale\nSunday at 10");
        assert!(l.handle("read", &json!({})).unwrap().0["text"].as_str().unwrap().contains("Sunday at 10"));
        l.handle("undo", &json!({})).unwrap();
        let again = Design::open(&d.join("Downloads/Garden sale.designcraft")).unwrap();
        assert_eq!(again.doc["stories"][story.to_string()]["text"], "Garden sale\nSaturday at 9");
        // Joy changes a text by its number, naming the file.
        l.handle("back", &json!({})).unwrap();
        l.handle("set", &json!({ "query": "garden sale", "story": story, "text": "Big sale" })).unwrap();
        assert!(l.handle("read", &json!({})).unwrap().0["text"].as_str().unwrap().contains("Big sale"));
        assert!(l.handle("open", &json!({ "path": "Downloads/notes.txt" })).is_err());
        assert!(l.handle("open", &json!({ "path": "../../etc/passwd" })).is_err());
    }
}
