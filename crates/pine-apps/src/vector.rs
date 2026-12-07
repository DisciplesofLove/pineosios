//! Vector: drawings (.svg) on the phone. The phone side of JoyCreate's
//! Vector Studio (VectorCraft).
//!
//! Lists the drawings in Documents, Pictures and Downloads and makes new
//! ones. The drawing itself (select, move, colors, shapes, pen, text) happens
//! on the screen, on the SVG itself (pine-shell/assets/apps.js, `vectorMount`);
//! this side hands the file over (`text`) and saves the result (`save`), as a
//! new copy next to the original unless asked to replace it.
use crate::writer::{human, import_picked_into, mtime, safe_stem};
use crate::{arg_str, say_when};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SvgRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenSvg { pub path: String, pub name: String, pub size: String, pub ver: i64, pub saved: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VectorView { pub query: String, pub files: Vec<SvgRow>, pub open: Option<OpenSvg>, pub error: Option<String> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Vector {
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    open: Option<String>,
    #[serde(skip)]
    saved: Option<String>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

const FOLDERS: &[&str] = &["Documents", "Pictures", "Downloads", ""];
const MAX_BYTES: u64 = 10 << 20;

/// A new drawing: a white page, 800 by 600.
pub const BLANK: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"600\" viewBox=\"0 0 800 600\">\n<rect width=\"800\" height=\"600\" fill=\"#ffffff\"/>\n</svg>\n";

pub fn is_svg(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("svg"))
}

/// Looks like an SVG drawing (an <svg> element near the start).
pub fn looks_svg(t: &str) -> bool {
    let head: String = t.chars().take(4096).collect::<String>().to_lowercase();
    head.contains("<svg")
}

impl Vector {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }
    pub fn inner(&self) -> bool { self.open.is_some() }

    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() { if let Component::Normal(s) = c { p.push(s) } }
        p
    }
    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default() }

    pub fn drawings(&self) -> Vec<(PathBuf, std::fs::Metadata)> {
        let mut out = Vec::new();
        for f in FOLDERS {
            let Ok(rd) = std::fs::read_dir(self.inside(f)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(m) = e.metadata() else { continue };
                if m.is_file() && !e.file_name().to_string_lossy().starts_with('.') && is_svg(&p) { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() && is_svg(&full) { return Ok(self.rel(&full)) }
            return Err(format!("There's no drawing at {p}"));
        }
        let q = match arg_str(a, "query").or_else(|| arg_str(a, "name")) { Some(q) if !q.trim().is_empty() => q.trim().to_lowercase(), _ => {
            return self.open.clone().ok_or_else(|| "Which drawing?".to_string())
        } };
        let all = self.drawings();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        all.iter().find(|(p, _)| stem(p) == q).or_else(|| all.iter().find(|(p, _)| stem(p).contains(&q)))
            .map(|(p, _)| self.rel(p)).ok_or_else(|| format!("No drawing called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) {
        if self.open.as_deref() != Some(rel) { self.saved = None }
        self.open = Some(rel.to_string());
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
    }

    /// `<stem>.svg` in `dir`, or `<stem> 2.svg` and so on if that's taken.
    fn unique(dir: &Path, stem: &str) -> PathBuf {
        let mut p = dir.join(format!("{stem}.svg"));
        let mut n = 2;
        while p.exists() { p = dir.join(format!("{stem} {n}.svg")); n += 1 }
        p
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        self.error = None;
        let r = self.handle_inner(method, a);
        if let Err(e) = &r { if a.get("ui") == Some(&json!(true)) { self.error = Some(e.clone()) } }
        r
    }

    fn handle_inner(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "list" | "find" => {
                let q = arg_str(a, "query").unwrap_or("").trim().to_lowercase();
                if method == "find" { self.query = q.clone() }
                let v: Vec<Value> = self.drawings().into_iter()
                    .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                    .take(30).map(|(p, m)| json!({ "path": self.rel(&p), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "when": say_when(mtime(&m)) })).collect();
                (json!(v), false)
            }
            "open" => {
                let rel = self.find(a)?;
                self.open_rel(&rel);
                (json!({ "path": rel, "name": Path::new(&rel).file_name().map(|n| n.to_string_lossy().into_owned()) }), true)
            }
            "new" => {
                let name = arg_str(a, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Drawing");
                let stem = safe_stem(name.trim_end_matches(".svg"));
                let dir = self.inside("Documents");
                let _ = std::fs::create_dir_all(&dir);
                let p = Self::unique(&dir, &stem);
                std::fs::write(&p, BLANK).map_err(|e| format!("Couldn't make it: {e}"))?;
                let rel = self.rel(&p);
                self.open_rel(&rel);
                (json!({ "open": "vector", "path": rel }), true)
            }
            "back" | "close" => { self.open = None; self.saved = None; (json!({}), false) }
            "text" => {
                let rel = self.find(a)?;
                let p = self.inside(&rel);
                let m = std::fs::metadata(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                if m.len() > MAX_BYTES { return Err(format!("This drawing is {}, too big to edit on the phone.", human(m.len()))) }
                let b = std::fs::read(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                let t = String::from_utf8_lossy(&b).into_owned();
                if !looks_svg(&t) { return Err("This file isn't an SVG drawing".into()) }
                (json!({ "text": t }), false)
            }
            // The drawing from the screen: a new copy ("… edited.svg") next to
            // the original, or over it with replace.
            "save" => {
                let rel = self.find(a)?;
                let text = arg_str(a, "text").ok_or("missing 'text'")?;
                if !looks_svg(text) { return Err("That isn't an SVG drawing".into()) }
                if text.len() as u64 > MAX_BYTES { return Err("This drawing is too big to save on the phone".into()) }
                let orig = self.inside(&rel);
                let path = if a.get("replace") == Some(&json!(true)) { orig } else {
                    let dir = orig.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone());
                    let stem = safe_stem(&orig.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                    let stem = stem.trim_end_matches(" edited").to_string();
                    let mut p = dir.join(format!("{stem} edited.svg"));
                    let mut n = 2;
                    while p.exists() { p = dir.join(format!("{stem} edited {n}.svg")); n += 1 }
                    p
                };
                std::fs::write(&path, text).map_err(|e| format!("Couldn't save it: {e}"))?;
                let new = self.rel(&path);
                self.open_rel(&new);
                self.saved = Some(format!("Saved as {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                (json!({ "saved": new, "size": human(text.len() as u64) }), true)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.open.as_deref() == Some(rel.as_str()) { self.open = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked_into(&self.root, a, is_svg, "Documents")?;
                self.open_rel(&rel);
                (json!({ "open": "vector", "path": rel }), true)
            }
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Drawing.svg").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                let p = Path::new(&name);
                if !is_svg(p) { return Err("Vector opens .svg drawings".into()) }
                let bytes = crate::net::get_bytes(url)?;
                let stem = safe_stem(&p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                let dir = self.inside("Documents");
                let _ = std::fs::create_dir_all(&dir);
                let mut path = dir.join(format!("{stem}.svg"));
                let mut n = 2;
                while path.exists() && std::fs::read(&path).map_or(true, |b| b != bytes) { path = dir.join(format!("{stem} ({n}).svg")); n += 1 }
                if !path.exists() { std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.open_rel(&rel);
                (json!({ "open": "vector", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.open.as_ref().ok_or("Open a drawing first")?;
                (json!({ "ask": format!("About my drawing \"{}\" (Vector, path {o}): {req}", Path::new(o).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) }), false)
            }
            m => return Err(format!("Vector can't '{m}'")),
        })
    }

    pub fn view(&self) -> VectorView {
        let open = self.open.as_ref().and_then(|rel| {
            let m = std::fs::metadata(self.inside(rel)).ok()?;
            Some(OpenSvg { path: rel.clone(), name: Path::new(rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), size: human(m.len()), ver: mtime(&m), saved: self.saved.clone().unwrap_or_default() })
        });
        let q = self.query.clone();
        let files = if open.is_some() { vec![] } else {
            self.drawings().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(60)
                .map(|(p, m)| {
                    let rel = self.rel(&p);
                    SvgRow { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(), when: say_when(mtime(&m)), size: human(m.len()), path: rel }
                }).collect()
        };
        VectorView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_open_save_copy_and_replace() {
        let d = std::env::temp_dir().join(format!("pine-vector-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Downloads")).unwrap();
        let logo = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\"/></svg>";
        std::fs::write(d.join("Downloads/Logo.svg"), logo).unwrap();
        std::fs::write(d.join("Downloads/Fake.svg"), "hello").unwrap();
        std::fs::write(d.join("Downloads/notes.txt"), "x").unwrap();
        let mut v = Vector::default();
        v.set_root(d.clone());
        let mut names: Vec<_> = v.view().files.iter().map(|f| f.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["Fake.svg", "Logo.svg"]);
        v.handle("open", &json!({ "query": "logo" })).unwrap();
        assert_eq!(v.handle("text", &json!({})).unwrap().0["text"], logo);
        assert!(v.handle("text", &json!({ "path": "Downloads/Fake.svg" })).is_err(), "not a drawing");
        let edited = "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"3\" height=\"3\"/></svg>";
        let r = v.handle("save", &json!({ "text": edited })).unwrap().0;
        assert_eq!(r["saved"], "Downloads/Logo edited.svg");
        assert_eq!(std::fs::read_to_string(d.join("Downloads/Logo.svg")).unwrap(), logo, "the original is kept");
        assert_eq!(v.view().open.unwrap().saved, "Saved as Logo edited.svg");
        assert_eq!(v.handle("save", &json!({ "text": edited })).unwrap().0["saved"], "Downloads/Logo edited 2.svg");
        v.handle("save", &json!({ "path": "Downloads/Logo.svg", "text": edited, "replace": true })).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("Downloads/Logo.svg")).unwrap(), edited);
        assert!(v.handle("save", &json!({ "text": "hello" })).is_err());
        // New drawings go in Documents, and don't overwrite each other.
        assert_eq!(v.handle("new", &json!({})).unwrap().0["path"], "Documents/Drawing.svg");
        assert_eq!(v.handle("new", &json!({})).unwrap().0["path"], "Documents/Drawing 2.svg");
        assert_eq!(std::fs::read_to_string(d.join("Documents/Drawing.svg")).unwrap(), BLANK);
        assert!(v.handle("open", &json!({ "path": "Downloads/notes.txt" })).is_err());
    }
}
