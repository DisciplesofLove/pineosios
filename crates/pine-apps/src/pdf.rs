//! PDF: read PDF files on the phone, no other app or account needed. The
//! phone side of JoyCreate's PDF Studio (PdfCraft).
//!
//! Lists the PDFs in the phone's Documents and Downloads and shows one page
//! after another, zoomable. The pages are drawn in the web view by pdf.js
//! (Mozilla, Apache-2.0, bundled in pine-mobile/assets/pdfjs, never fetched
//! from the network); this side finds the files and hands their bytes over
//! (`bytes`). A Done card opens PDFs ATOM made on the PC here (`fetch`).
use crate::writer::{human, import_picked, mtime, safe_stem, FOLDERS};
use crate::{arg_str, say_when};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PdfRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenPdf {
    pub path: String,
    pub name: String,
    pub size: String,
    /// Changes when the file does, so the screen knows to load it again.
    pub ver: i64,
    /// Zoom, in percent of the screen's width.
    pub zoom: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PdfView { pub query: String, pub files: Vec<PdfRow>, pub open: Option<OpenPdf>, pub error: Option<String> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Pdf {
    /// Files opened lately (paths under the Files root), newest first.
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    open: Option<(String, u32)>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

/// Biggest PDF handed to the screen at once (it goes over as text).
const MAX_BYTES: u64 = 40 << 20;
pub const ZOOMS: &[u32] = &[50, 75, 100, 125, 150, 200, 300];

pub fn is_pdf(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) }

/// Plain base64 (with padding), for handing bytes to the web view.
pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }) }
    }
    s
}

impl Pdf {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }

    pub fn inner(&self) -> bool { self.open.is_some() }

    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() { if let Component::Normal(s) = c { p.push(s) } }
        p
    }

    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default() }

    /// PDFs on the phone, newest first.
    pub fn documents(&self) -> Vec<(PathBuf, std::fs::Metadata)> {
        let mut out = Vec::new();
        for f in FOLDERS {
            let Ok(rd) = std::fs::read_dir(self.inside(f)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(m) = e.metadata() else { continue };
                if m.is_file() && !e.file_name().to_string_lossy().starts_with('.') && is_pdf(&p) { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() && is_pdf(&full) { return Ok(self.rel(&full)) }
            return Err(format!("There's no PDF at {p}"));
        }
        let q = match arg_str(a, "query").or_else(|| arg_str(a, "name")) { Some(q) if !q.trim().is_empty() => q.trim().trim_end_matches(".pdf").to_lowercase(), _ => {
            return self.open.as_ref().map(|o| o.0.clone()).ok_or_else(|| "Which PDF?".to_string())
        } };
        let docs = self.documents();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        docs.iter().find(|(p, _)| stem(p) == q)
            .or_else(|| docs.iter().find(|(p, _)| stem(p).contains(&q)))
            .or_else(|| { let w: Vec<&str> = q.split_whitespace().collect(); docs.iter().find(|(p, _)| { let s = stem(p); w.iter().all(|x| s.contains(x)) }) })
            .map(|(p, _)| self.rel(p))
            .ok_or_else(|| format!("No PDF called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) {
        if self.open.as_ref().is_some_and(|o| o.0 == rel) { return }
        self.open = Some((rel.to_string(), 100));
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
                let v: Vec<Value> = self.documents().into_iter()
                    .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                    .take(30).map(|(p, m)| json!({ "path": self.rel(&p), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "when": say_when(mtime(&m)), "size": human(m.len()) })).collect();
                (json!(v), false)
            }
            "open" => {
                let rel = self.find(a)?;
                self.open_rel(&rel);
                let m = std::fs::metadata(self.inside(&rel)).map_err(|e| e.to_string())?;
                (json!({ "path": rel, "name": Path::new(&rel).file_name().map(|n| n.to_string_lossy().into_owned()), "size": human(m.len()) }), true)
            }
            "back" | "close" => { self.open = None; (json!({}), false) }
            "zoom" => {
                let o = self.open.as_mut().ok_or("No PDF is open")?;
                let i = ZOOMS.iter().position(|z| *z >= o.1).unwrap_or(2);
                o.1 = match arg_str(a, "to") {
                    Some("in") => ZOOMS[(i + 1).min(ZOOMS.len() - 1)],
                    Some("out") => ZOOMS[i.saturating_sub(1)],
                    _ => 100,
                };
                (json!({ "zoom": o.1 }), false)
            }
            // The file's bytes for the screen to draw, as base64.
            "bytes" => {
                let rel = self.find(a)?;
                let p = self.inside(&rel);
                let m = std::fs::metadata(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                if m.len() > MAX_BYTES { return Err(format!("This PDF is {}, too big to show on the phone (up to {}).", human(m.len()), human(MAX_BYTES))) }
                let b = std::fs::read(&p).map_err(|e| format!("Couldn't open it: {e}"))?;
                if !b.starts_with(b"%PDF") && !b[..b.len().min(1024)].windows(4).any(|w| w == b"%PDF") { return Err("That file isn't a PDF".into()) }
                (json!({ "b64": base64(&b) }), false)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.open.as_ref().is_some_and(|o| o.0 == rel) { self.open = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked(&self.root, a, is_pdf)?;
                self.open = None;
                self.open_rel(&rel);
                (json!({ "open": "pdf", "path": rel }), true)
            }
            // A PDF ATOM made on the PC (from a Done card): saved into Documents and opened.
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Document.pdf").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                let p = Path::new(&name);
                if !is_pdf(p) { return Err("PDF opens .pdf files".into()) }
                let bytes = crate::net::get_bytes(url)?;
                let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Document".into());
                let dir = self.inside("Documents");
                let same = dir.join(format!("{}.pdf", safe_stem(&stem)));
                let path = if std::fs::read(&same).is_ok_and(|b| b == bytes) { same } else {
                    let mut p = dir.join(format!("{}.pdf", safe_stem(&stem)));
                    let mut n = 2;
                    while p.exists() { p = dir.join(format!("{} ({n}).pdf", safe_stem(&stem))); n += 1 }
                    p
                };
                if !path.exists() { let _ = std::fs::create_dir_all(&dir); std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.open = None;
                self.open_rel(&rel);
                (json!({ "open": "pdf", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.open.as_ref().ok_or("Open a PDF first")?;
                (json!({ "ask": format!("About my PDF \"{}\" (path {}): {req}", Path::new(&o.0).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), o.0) }), false)
            }
            m => return Err(format!("PDF can't '{m}'")),
        })
    }

    pub fn view(&self) -> PdfView {
        let open = self.open.as_ref().and_then(|(rel, zoom)| {
            let m = std::fs::metadata(self.inside(rel)).ok()?;
            Some(OpenPdf { path: rel.clone(), name: Path::new(rel).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), size: human(m.len()), ver: mtime(&m), zoom: *zoom })
        });
        let q = self.query.clone();
        let files = if open.is_some() { vec![] } else {
            self.documents().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(50)
                .map(|(p, m)| {
                    let rel = self.rel(&p);
                    PdfRow {
                        name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(),
                        when: say_when(mtime(&m)), size: human(m.len()), path: rel,
                    }
                }).collect()
        };
        PdfView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn list_open_zoom_bytes() {
        let d = std::env::temp_dir().join(format!("pine-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Downloads")).unwrap();
        std::fs::create_dir_all(d.join("Documents")).unwrap();
        std::fs::write(d.join("Downloads/Lease agreement.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
        std::fs::write(d.join("Documents/notes.txt"), b"hi").unwrap();
        std::fs::write(d.join("Documents/fake.pdf"), b"hello").unwrap();
        let mut p = Pdf::default();
        p.set_root(d.clone());
        let names: Vec<String> = p.view().files.into_iter().map(|f| f.name).collect();
        assert!(names.contains(&"Lease agreement".to_string()) && !names.contains(&"notes".to_string()));
        p.handle("open", &json!({ "query": "lease" })).unwrap();
        let o = p.view().open.unwrap();
        assert_eq!((o.path.as_str(), o.zoom), ("Downloads/Lease agreement.pdf", 100));
        p.handle("zoom", &json!({ "to": "in" })).unwrap();
        assert_eq!(p.view().open.unwrap().zoom, 125);
        let b = p.handle("bytes", &json!({ "path": "Downloads/Lease agreement.pdf" })).unwrap().0;
        assert_eq!(b["b64"], base64(b"%PDF-1.4\n%%EOF\n"));
        assert!(p.handle("bytes", &json!({ "path": "Documents/fake.pdf" })).is_err());
        assert!(p.handle("open", &json!({ "path": "../../etc/passwd" })).is_err());
        assert!(p.handle("open", &json!({ "path": "Documents/notes.txt" })).is_err());
        p.handle("back", &json!({})).unwrap();
        assert!(p.view().open.is_none());
        // From the phone's file picker: moved into Documents and opened.
        let picked = d.join("cache/pine-picked");
        std::fs::create_dir_all(&picked).unwrap();
        std::fs::write(picked.join("x"), b"%PDF-1.7 bill").unwrap();
        let r = p.handle("import", &json!({ "from": picked.join("x"), "name": "Power bill.pdf" })).unwrap().0;
        assert_eq!(r["path"], "Documents/Power bill.pdf");
        assert!(!picked.join("x").exists() && p.view().open.unwrap().name == "Power bill");
        std::fs::write(picked.join("y"), b"%PDF-1.7 bill").unwrap();
        assert_eq!(p.handle("import", &json!({ "from": picked.join("y"), "name": "Power bill.pdf" })).unwrap().0["path"], "Documents/Power bill.pdf", "same file again: no copy");
        std::fs::write(d.join("Documents/secret.pdf"), b"%PDF").unwrap();
        assert!(p.handle("import", &json!({ "from": d.join("Documents/secret.pdf"), "name": "a.pdf" })).is_err(), "only from the picker's folder");
    }
}
