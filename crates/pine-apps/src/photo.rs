//! Photo: edit pictures on the phone. The phone side of JoyCreate's Photo
//! Editor (PhotoCraft).
//!
//! Lists the pictures in Pictures, Downloads and Documents. The editing
//! itself (crop, rotate, flip, light, contrast, color, warmth) happens on
//! the screen, in a canvas (pine-shell/assets/apps.js, `photoMount`); this
//! side hands the picture over (`bytes`) and saves the result (`save`), as a
//! new copy next to the original unless asked to replace it.
use crate::pdf::base64;
use crate::writer::{human, import_picked_into, mtime, safe_stem};
use crate::{arg_str, say_when};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PicRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenPic { pub path: String, pub name: String, pub size: String, pub ver: i64, pub saved: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PhotoView { pub query: String, pub files: Vec<PicRow>, pub open: Option<OpenPic>, pub error: Option<String> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Photo {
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

const FOLDERS: &[&str] = &["Pictures", "Downloads", "Documents", ""];
const MAX_BYTES: u64 = 30 << 20;

pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| matches!(e.to_string_lossy().to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
}

/// Plain base64 back to bytes (whitespace skipped).
pub fn unbase64(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' => break, b' ' | b'\n' | b'\r' | b'\t' => continue, _ => return Err("bad picture data".into()) };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1 }
    }
    Ok(out)
}

impl Photo {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }
    pub fn inner(&self) -> bool { self.open.is_some() }

    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() { if let Component::Normal(s) = c { p.push(s) } }
        p
    }
    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default() }

    pub fn pictures(&self) -> Vec<(PathBuf, std::fs::Metadata)> {
        let mut out = Vec::new();
        for f in FOLDERS {
            let Ok(rd) = std::fs::read_dir(self.inside(f)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(m) = e.metadata() else { continue };
                if m.is_file() && !e.file_name().to_string_lossy().starts_with('.') && is_picture(&p) { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() && is_picture(&full) { return Ok(self.rel(&full)) }
            return Err(format!("There's no picture at {p}"));
        }
        let q = match arg_str(a, "query").or_else(|| arg_str(a, "name")) { Some(q) if !q.trim().is_empty() => q.trim().to_lowercase(), _ => {
            return self.open.clone().ok_or_else(|| "Which picture?".to_string())
        } };
        let pics = self.pictures();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        pics.iter().find(|(p, _)| stem(p) == q).or_else(|| pics.iter().find(|(p, _)| stem(p).contains(&q)))
            .map(|(p, _)| self.rel(p)).ok_or_else(|| format!("No picture called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) {
        if self.open.as_deref() != Some(rel) { self.saved = None }
        self.open = Some(rel.to_string());
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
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
                let v: Vec<Value> = self.pictures().into_iter()
                    .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                    .take(30).map(|(p, m)| json!({ "path": self.rel(&p), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "when": say_when(mtime(&m)) })).collect();
                (json!(v), false)
            }
            "open" => {
                let rel = self.find(a)?;
                self.open_rel(&rel);
                (json!({ "path": rel, "name": Path::new(&rel).file_name().map(|n| n.to_string_lossy().into_owned()) }), true)
            }
            "back" | "close" => { self.open = None; self.saved = None; (json!({}), false) }
            "bytes" => {
                let rel = self.find(a)?;
                let p = self.inside(&rel);
                let m = std::fs::metadata(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                if m.len() > MAX_BYTES { return Err(format!("This picture is {}, too big to edit on the phone.", human(m.len()))) }
                let b = std::fs::read(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                let mime = match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() { Some("png") => "image/png", Some("webp") => "image/webp", _ => "image/jpeg" };
                (json!({ "b64": base64(&b), "mime": mime }), false)
            }
            // The edited picture from the screen: a new copy ("… edited.jpg") next
            // to the original, or over it with replace.
            "save" => {
                let rel = self.find(a)?;
                let data = arg_str(a, "b64").ok_or("missing 'b64'")?;
                let data = data.split_once(',').filter(|(h, _)| h.starts_with("data:")).map(|(_, d)| d).unwrap_or(data);
                let bytes = unbase64(data)?;
                let png = bytes.starts_with(b"\x89PNG");
                if !png && !bytes.starts_with(&[0xff, 0xd8]) { return Err("That isn't a picture".into()) }
                let orig = self.inside(&rel);
                let ext = if png { "png" } else { "jpg" };
                let path = if a.get("replace") == Some(&json!(true)) && orig.extension().is_some_and(|e| { let e = e.to_string_lossy().to_lowercase(); e == ext || (ext == "jpg" && e == "jpeg") }) { orig } else {
                    let dir = orig.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone());
                    let stem = safe_stem(&orig.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                    let stem = stem.trim_end_matches(" edited").to_string();
                    let mut p = dir.join(format!("{stem} edited.{ext}"));
                    let mut n = 2;
                    while p.exists() { p = dir.join(format!("{stem} edited {n}.{ext}")); n += 1 }
                    p
                };
                std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?;
                let new = self.rel(&path);
                self.open_rel(&new);
                self.saved = Some(format!("Saved as {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                (json!({ "saved": new, "size": human(bytes.len() as u64) }), true)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.open.as_deref() == Some(rel.as_str()) { self.open = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked_into(&self.root, a, is_picture, "Pictures")?;
                self.open_rel(&rel);
                (json!({ "open": "photo", "path": rel }), true)
            }
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Picture.jpg").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                let p = Path::new(&name);
                if !is_picture(p) { return Err("Photo opens .jpg, .png and .webp pictures".into()) }
                let bytes = crate::net::get_bytes(url)?;
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let stem = safe_stem(&p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                let dir = self.inside("Pictures");
                let _ = std::fs::create_dir_all(&dir);
                let mut path = dir.join(format!("{stem}.{ext}"));
                let mut n = 2;
                while path.exists() && std::fs::read(&path).map_or(true, |b| b != bytes) { path = dir.join(format!("{stem} ({n}).{ext}")); n += 1 }
                if !path.exists() { std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.open_rel(&rel);
                (json!({ "open": "photo", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.open.as_ref().ok_or("Open a picture first")?;
                (json!({ "ask": format!("About my picture \"{}\" (Photo, path {o}): {req}", Path::new(o).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) }), false)
            }
            m => return Err(format!("Photo can't '{m}'")),
        })
    }

    pub fn view(&self) -> PhotoView {
        let open = self.open.as_ref().and_then(|rel| {
            let m = std::fs::metadata(self.inside(rel)).ok()?;
            Some(OpenPic { path: rel.clone(), name: Path::new(rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), size: human(m.len()), ver: mtime(&m), saved: self.saved.clone().unwrap_or_default() })
        });
        let q = self.query.clone();
        let files = if open.is_some() { vec![] } else {
            self.pictures().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(60)
                .map(|(p, m)| {
                    let rel = self.rel(&p);
                    PicRow { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(), when: say_when(mtime(&m)), size: human(m.len()), path: rel }
                }).collect()
        };
        PhotoView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for b in [&b""[..], b"f", b"fo", b"foo", b"\xff\xd8\xff\x00hello"] { assert_eq!(unbase64(&base64(b)).unwrap(), b) }
    }

    #[test]
    fn list_open_save_copy_and_replace() {
        let d = std::env::temp_dir().join(format!("pine-photo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Pictures")).unwrap();
        let jpg = [0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];
        std::fs::write(d.join("Pictures/Beach.jpg"), jpg).unwrap();
        std::fs::write(d.join("Pictures/notes.txt"), b"x").unwrap();
        let mut p = Photo::default();
        p.set_root(d.clone());
        assert_eq!(p.view().files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Beach.jpg"]);
        p.handle("open", &json!({ "query": "beach" })).unwrap();
        assert_eq!(p.handle("bytes", &json!({})).unwrap().0["b64"], base64(&jpg));
        let edited = [0xff, 0xd8, 9, 9];
        let r = p.handle("save", &json!({ "b64": format!("data:image/jpeg;base64,{}", base64(&edited)) })).unwrap().0;
        assert_eq!(r["saved"], "Pictures/Beach edited.jpg");
        assert_eq!(std::fs::read(d.join("Pictures/Beach.jpg")).unwrap(), jpg, "the original is kept");
        assert_eq!(p.view().open.unwrap().saved, "Saved as Beach edited.jpg");
        // Editing the copy again makes "edited 2", not "edited edited".
        assert_eq!(p.handle("save", &json!({ "b64": base64(&edited) })).unwrap().0["saved"], "Pictures/Beach edited 2.jpg");
        p.handle("save", &json!({ "path": "Pictures/Beach.jpg", "b64": base64(&edited), "replace": true })).unwrap();
        assert_eq!(std::fs::read(d.join("Pictures/Beach.jpg")).unwrap(), edited);
        assert!(p.handle("save", &json!({ "b64": base64(b"hello") })).is_err());
        assert!(p.handle("open", &json!({ "path": "Pictures/notes.txt" })).is_err());
    }
}
