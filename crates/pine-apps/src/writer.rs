//! Writer: Word documents on the phone, no Office account needed. The
//! phone side of JoyCreate's Writer studio (WordCraft).
//!
//! Opens .docx, .md and .txt files from the phone's Documents and
//! Downloads, shows them formatted, and lets you change any paragraph (its
//! text, bold/italic/underline with `**`, `*`, `__`, and its kind: title,
//! heading, bullets...). Every change is saved to the file at once, and
//! Undo steps back. Joy can make, read and rewrite documents through the
//! same methods (tools in pine-agent/src/apps.rs), and documents ATOM makes
//! on the PC open here from the Done card (`writer.fetch`).
use crate::docx::{self, Doc, Format, Kind, Shown};
use crate::{arg_str, arg_u64, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DocRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String, pub kind: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SpanView { pub t: String, #[serde(default)] pub b: bool, #[serde(default)] pub i: bool, #[serde(default)] pub u: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BlockView {
    pub i: usize,
    /// title, h1, h2, h3, body, bullet, number, quote, table, other
    pub kind: String,
    pub spans: Vec<SpanView>,
    pub rows: Vec<Vec<String>>,
    /// Why it can't be changed here (picture, equation, field, box), if it can't.
    pub locked: Option<String>,
    /// Its place in a numbered list (1, 2, 3...), for drawing.
    pub n: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EditView { pub i: usize, pub text: String, pub kind: String, pub new: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenDoc {
    pub path: String,
    pub name: String,
    pub format: String,
    pub blocks: Vec<BlockView>,
    pub editing: Option<EditView>,
    pub can_undo: bool,
    pub words: usize,
    /// Changes so far, so a redraw can tell an old editor from a new one.
    pub ver: u64,
    pub saved: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WriterView {
    pub query: String,
    pub files: Vec<DocRow>,
    pub open: Option<OpenDoc>,
    pub error: Option<String>,
    /// The kinds a paragraph can be: (id, label).
    pub kinds: Vec<(String, String)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Writer {
    /// Files opened lately (paths under the Files root), newest first.
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    doc: Option<Open>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

#[derive(Debug)]
struct Open { rel: String, doc: Doc, undo: Vec<Vec<String>>, editing: Option<(usize, bool)>, ver: u64, saved: i64 }

/// Folders Writer looks in for documents, under the Files root.
pub(crate) const FOLDERS: &[&str] = &["Documents", "Downloads", ""];

pub(crate) fn human(n: u64) -> String {
    match n { n if n < 1024 => format!("{n} B"), n if n < 1 << 20 => format!("{:.0} KB", n as f64 / 1024.0), n => format!("{:.1} MB", n as f64 / 1048576.0) }
}

pub(crate) fn mtime(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// A file the owner picked from the phone's own storage (the system file
/// picker), copied by the app into a folder named `pine-picked`: moved into
/// `root/Documents` (the same name and bytes = the file already there).
/// Returns the path under `root`.
pub(crate) fn import_picked(root: &Path, a: &Value, fits: impl Fn(&Path) -> bool) -> Result<String, String> { import_picked_into(root, a, fits, "Documents") }

/// [`import_picked`] into another folder (pictures go to Pictures).
pub(crate) fn import_picked_into(root: &Path, a: &Value, fits: impl Fn(&Path) -> bool, folder: &str) -> Result<String, String> {
    let from = PathBuf::from(arg_str(a, "from").ok_or("missing 'from'")?);
    if from.parent().and_then(|d| d.file_name()).is_none_or(|n| n != "pine-picked") || !from.is_file() { return Err("That file can't be brought in".into()) }
    let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let p = Path::new(&name);
    if !fits(p) { return Err(format!("This app can't open {name}")) }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = safe_stem(&p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let bytes = std::fs::read(&from).map_err(|e| format!("Couldn't read it: {e}"))?;
    let dir = root.join(folder);
    let _ = std::fs::create_dir_all(&dir);
    let mut path = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while path.exists() && std::fs::read(&path).map_or(true, |b| b != bytes) { path = dir.join(format!("{stem} ({n}).{ext}")); n += 1 }
    if !path.exists() { std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
    let _ = std::fs::remove_file(&from);
    Ok(path.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default())
}

/// A file name from a title: no path characters, not empty.
pub fn safe_stem(title: &str) -> String {
    let s: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.trim_matches('.').chars().take(80).collect();
    if s.trim().is_empty() { "Untitled".into() } else { s.trim().to_string() }
}

impl Writer {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }

    pub fn inner(&self) -> bool { self.doc.is_some() }

    /// A path under the root; ".." and absolute paths can't climb out.
    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() { if let Component::Normal(s) = c { p.push(s) } }
        p
    }

    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default() }

    /// Documents on the phone, newest first.
    pub fn documents(&self) -> Vec<(PathBuf, std::fs::Metadata)> {
        let mut out = Vec::new();
        for f in FOLDERS {
            let Ok(rd) = std::fs::read_dir(self.inside(f)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(m) = e.metadata() else { continue };
                let name = e.file_name().to_string_lossy().into_owned();
                if m.is_file() && !name.starts_with('.') && !name.starts_with("~$") && Format::of(&p).is_some() { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn unique(&self, folder: &str, title: &str, ext: &str) -> PathBuf {
        let stem = safe_stem(title);
        let dir = self.inside(folder);
        let mut p = dir.join(format!("{stem}.{ext}"));
        let mut n = 2;
        while p.exists() { p = dir.join(format!("{stem} ({n}).{ext}")); n += 1 }
        p
    }

    /// A document named by `path`, or the best match for `query`/`title`/`name`.
    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() { return Ok(self.rel(&full)) }
            return Err(format!("There's no document at {p}"));
        }
        let q = arg_str(a, "query").or_else(|| arg_str(a, "title")).or_else(|| arg_str(a, "name"));
        let q = match q { Some(q) if !q.trim().is_empty() => q.trim().to_lowercase(), _ => {
            return self.doc.as_ref().map(|o| o.rel.clone()).ok_or_else(|| "Which document?".to_string())
        } };
        let docs = self.documents();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        docs.iter().find(|(p, _)| stem(p) == q || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == q))
            .or_else(|| docs.iter().find(|(p, _)| stem(p).contains(&q)))
            .or_else(|| { let words: Vec<&str> = q.split_whitespace().collect(); docs.iter().find(|(p, _)| { let s = stem(p); words.iter().all(|w| s.contains(w)) }) })
            .map(|(p, _)| self.rel(p))
            .ok_or_else(|| format!("No document called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) -> Result<(), String> {
        if self.doc.as_ref().is_some_and(|o| o.rel == rel) { return Ok(()) }
        let doc = Doc::open(&self.inside(rel))?;
        self.doc = Some(Open { rel: rel.to_string(), doc, undo: Vec::new(), editing: None, ver: 0, saved: 0 });
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
        Ok(())
    }

    fn cur(&mut self) -> Result<&mut Open, String> { self.doc.as_mut().ok_or_else(|| "No document is open. Open one first.".to_string()) }

    /// Saves the open document after a change (keeping a step for Undo).
    fn changed(&mut self, before: Vec<String>) -> Result<(), String> {
        let root = self.root.clone();
        // A new "Untitled" document takes its name from its first words.
        let rename = self.doc.as_ref().filter(|o| before.is_empty() && o.undo.is_empty() && Path::new(&o.rel).file_stem().is_some_and(|s| s.to_string_lossy().starts_with("Untitled")))
            .and_then(|o| { let t: String = o.doc.plain().lines().next().unwrap_or("").split_whitespace().take(8).collect::<Vec<_>>().join(" "); (!t.is_empty()).then_some((o.rel.clone(), t)) });
        if let Some((old, title)) = rename {
            let ext = Path::new(&old).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "docx".into());
            let folder = old.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default();
            let new = self.unique(&folder, &title, &ext);
            if std::fs::rename(root.join(&old), &new).is_ok() {
                let rel = self.rel(&new);
                for r in self.recent.iter_mut() { if *r == old { *r = rel.clone() } }
                if let Some(o) = self.doc.as_mut() { o.rel = rel }
            }
        }
        let o = self.cur()?;
        o.undo.push(before);
        if o.undo.len() > 50 { o.undo.remove(0); }
        o.ver += 1;
        o.doc.save(&root.join(&o.rel))?;
        o.saved = now_ms();
        Ok(())
    }

    fn doc_info(&self) -> Value {
        match &self.doc {
            Some(o) => json!({ "path": o.rel, "name": Path::new(&o.rel).file_name().map(|n| n.to_string_lossy().into_owned()), "paragraphs": o.doc.len(), "words": o.doc.words() }),
            None => json!(null),
        }
    }

    /// Makes a new document. `text` is Markdown-ish: `# Heading`, `- bullet`, `**bold**`.
    fn create(&mut self, a: &Value) -> Result<Value, String> {
        let text = arg_str(a, "text").or_else(|| arg_str(a, "body")).unwrap_or("");
        let title = arg_str(a, "title").or_else(|| arg_str(a, "name")).map(str::trim).filter(|t| !t.is_empty()).map(String::from)
            .unwrap_or_else(|| docx::md_paras(text).first().map(|(_, t)| docx::unmark(t).iter().map(|s| s.text.clone()).collect::<String>()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Untitled".into()));
        let title = title.trim_end_matches(".docx").to_string();
        let mut doc = if text.trim().is_empty() { Doc::blank() } else { Doc::from_markdown(text, Format::Docx) };
        if text.trim().is_empty() && arg_str(a, "title").is_some() { doc.insert(0, Kind::Title, &title) }
        let path = self.unique("Documents", &title, "docx");
        doc.save(&path)?;
        let rel = self.rel(&path);
        self.doc = None;
        self.open_rel(&rel)?;
        if let Some(o) = self.doc.as_mut() {
            // A blank page starts in the editor.
            if o.doc.is_empty() { o.editing = Some((0, true)) }
        }
        Ok(json!({ "made": rel, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "paragraphs": self.doc.as_ref().map(|o| o.doc.len()) }))
    }

    /// Returns (result, writer.json changed).
    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        self.error = None;
        let r = self.handle_inner(method, a);
        if let Err(e) = &r { if a.get("ui") == Some(&json!(true)) || a.get("from_ui").is_some() { self.error = Some(e.clone()) } }
        r
    }

    fn handle_inner(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let kind_arg = |a: &Value| arg_str(a, "kind").or_else(|| arg_str(a, "style")).and_then(Kind::from_id);
        // 1-based for Joy ("paragraph 3"); the screen sends 0-based `i`.
        let index = |a: &Value| -> Option<usize> { arg_u64(a, "i").map(|i| i as usize).or_else(|| arg_u64(a, "paragraph").filter(|&p| p > 0).map(|p| p as usize - 1)) };
        // Joy names the document: open it first.
        if matches!(method, "set" | "replace" | "style" | "delete_paragraph" | "remove") && (arg_str(a, "path").is_some() || arg_str(a, "query").is_some_and(|q| !q.trim().is_empty())) {
            let rel = self.find(a)?;
            self.open_rel(&rel)?;
        }
        Ok(match method {
            "list" | "find" => {
                let q = arg_str(a, "query").unwrap_or("").trim().to_lowercase();
                if method == "find" { self.query = q.clone() }
                let v: Vec<Value> = self.documents().into_iter()
                    .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                    .take(30).map(|(p, m)| json!({ "path": self.rel(&p), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()), "when": say_when(mtime(&m)) })).collect();
                (json!(v), false)
            }
            "new" | "create" | "write" => (self.create(a)?, true),
            "open" => {
                let rel = self.find(a)?;
                self.open_rel(&rel)?;
                (self.doc_info(), true)
            }
            "read" | "get" => {
                let rel = self.find(a)?;
                self.open_rel(&rel)?;
                let o = self.doc.as_ref().unwrap();
                (json!({ "path": o.rel, "text": o.doc.markdown(true), "words": o.doc.words() }), true)
            }
            "back" | "close" => {
                match self.doc.as_mut() {
                    Some(o) if o.editing.is_some() && method == "back" => {
                        // Leaving a new empty paragraph drops it.
                        o.editing = None;
                    }
                    _ => self.doc = None,
                }
                (json!({}), false)
            }
            "edit" => {
                let i = index(a).ok_or("Which paragraph?")?;
                let o = self.cur()?;
                if !o.doc.editable(i) { return Err("That part has a picture, equation or field in it, so it can't be changed on the phone yet. Ask Joy to change it on the PC.".into()) }
                o.editing = Some((i, false));
                (json!({}), false)
            }
            "set" | "replace" => {
                let i = index(a).ok_or("Which paragraph?")?;
                let text = arg_str(a, "text").ok_or("missing 'text'")?.to_string();
                let o = self.cur()?;
                if i >= o.doc.len() { return Err(format!("The document has {} paragraphs", o.doc.len())) }
                let kind = kind_arg(a).or_else(|| match o.doc.shown(i) { Shown::Para { kind, .. } => Some(kind), _ => None }).unwrap_or(Kind::Body);
                let before = o.doc.blocks.clone();
                let n = o.doc.set(i, kind, &text)?;
                o.editing = None;
                self.changed(before)?;
                (json!({ "changed": i + 1, "paragraphs": n }), false)
            }
            "add" | "append" | "insert" => {
                let text = arg_str(a, "text").or_else(|| arg_str(a, "body")).unwrap_or("").to_string();
                if self.doc.is_none() || arg_str(a, "path").is_some() || arg_str(a, "query").is_some() || arg_str(a, "title").is_some() {
                    let rel = self.find(a)?;
                    self.open_rel(&rel)?;
                }
                let o = self.cur()?;
                // after: 0-based index on screen (-1 = top); Joy's `after` is 1-based ("after paragraph 2").
                let at = match (arg_str(a, "at"), a.get("after").and_then(Value::as_i64), arg_u64(a, "i")) {
                    (Some("top"), _, _) => 0,
                    (_, Some(n), _) => (n.max(0) as usize).min(o.doc.len()),
                    (_, None, Some(i)) => (i as usize + 1).min(o.doc.len()),
                    _ => o.doc.len(),
                };
                if text.trim().is_empty() {
                    // The + button: an empty paragraph to type into, added when saved.
                    o.editing = Some((at, true));
                    return Ok((json!({}), false));
                }
                let before = o.doc.blocks.clone();
                let paras = if let Some(k) = kind_arg(a) { text.lines().filter(|l| !l.trim().is_empty()).map(|l| (k, l.to_string())).collect() } else { docx::md_paras(&text) };
                let n = paras.len();
                for (j, (k, t)) in paras.into_iter().enumerate() { o.doc.insert(at + j, k, &t) }
                o.editing = None;
                self.changed(before)?;
                (json!({ "added": n, "at": at + 1 }), false)
            }
            // Saving the editor on a new paragraph.
            "put" => {
                let i = index(a).ok_or("Which paragraph?")?;
                let text = arg_str(a, "text").unwrap_or("").to_string();
                let o = self.cur()?;
                o.editing = None;
                if text.trim().is_empty() { return Ok((json!({}), false)) }
                let kind = kind_arg(a).unwrap_or(Kind::Body);
                let before = o.doc.blocks.clone();
                let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                for (j, l) in lines.iter().enumerate() { o.doc.insert(i + j, kind, l) }
                self.changed(before)?;
                (json!({ "added": lines.len() }), false)
            }
            "style" => {
                let i = index(a).ok_or("Which paragraph?")?;
                let kind = kind_arg(a).ok_or("Which style? (title, h1, h2, h3, body, bullet, number, quote)")?;
                let o = self.cur()?;
                let Shown::Para { spans, locked: None, .. } = o.doc.shown(i) else { return Err("That part can't be changed on the phone yet.".into()) };
                let before = o.doc.blocks.clone();
                o.doc.set(i, kind, &docx::marked(&spans))?;
                self.changed(before)?;
                (json!({ "styled": i + 1, "kind": kind.id() }), false)
            }
            "delete_paragraph" | "remove" => {
                let i = index(a).ok_or("Which paragraph?")?;
                let o = self.cur()?;
                let before = o.doc.blocks.clone();
                if !o.doc.remove(i) { return Err("No such paragraph".into()) }
                o.editing = None;
                self.changed(before)?;
                (json!({ "removed": i + 1 }), false)
            }
            // Joy's big rewrite: the whole text, in Markdown. Parts the phone can't
            // edit (pictures, tables) are kept where `[[n]]` names them, else at the end.
            "rewrite" => {
                let text = arg_str(a, "text").ok_or("missing 'text'")?.to_string();
                if arg_str(a, "path").is_some() || arg_str(a, "query").is_some() { let rel = self.find(a)?; self.open_rel(&rel)?; }
                let o = self.cur()?;
                let before = o.doc.blocks.clone();
                let keep: Vec<usize> = (0..o.doc.len()).filter(|&i| !o.doc.editable(i)).collect();
                let mut used = Vec::new();
                let mut out_doc = o.doc.clone();
                out_doc.blocks.clear();
                for line in text.lines().filter(|l| !l.trim().is_empty()) {
                    let t = line.trim();
                    if let Some(n) = t.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")).and_then(|n| n.trim().parse::<usize>().ok()) {
                        if n >= 1 && keep.contains(&(n - 1)) { out_doc.blocks.push(before[n - 1].clone()); used.push(n - 1); }
                        continue;
                    }
                    // "[3] text" as Joy may copy it from read: drop the number.
                    let t = match t.strip_prefix('[').and_then(|r| r.split_once("] ")) { Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit()) => rest, _ => line };
                    let (k, body) = docx::md_line(t);
                    let n = out_doc.blocks.len();
                    out_doc.insert(n, k, &body);
                }
                for k in keep { if !used.contains(&k) { out_doc.blocks.push(before[k].clone()) } }
                o.doc = out_doc;
                o.editing = None;
                self.changed(before)?;
                (self.doc_info(), false)
            }
            "undo" => {
                let root = self.root.clone();
                let o = self.cur()?;
                let Some(prev) = o.undo.pop() else { return Err("Nothing to undo".into()) };
                o.doc.blocks = prev;
                o.editing = None;
                o.ver += 1;
                o.doc.save(&root.join(&o.rel))?;
                (json!({}), false)
            }
            "save_as_word" => {
                let o = self.doc.as_ref().ok_or("No document is open")?;
                if o.doc.format == Format::Docx { return Ok((json!({ "path": o.rel }), false)) }
                let mut d = Doc::blank();
                for (k, t) in docx::md_paras(&o.doc.markdown(false)) { let n = d.len(); d.insert(n, k, &t) }
                let stem = Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let path = self.unique("Documents", &stem, "docx");
                d.save(&path)?;
                let rel = self.rel(&path);
                self.doc = None;
                self.open_rel(&rel)?;
                (json!({ "path": rel }), true)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.doc.as_ref().is_some_and(|o| o.rel == rel) { self.doc = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked(&self.root, a, |p| Format::of(p).is_some())?;
                self.doc = None;
                self.open_rel(&rel)?;
                (json!({ "open": "writer", "path": rel }), true)
            }
            // A document ATOM made on the PC (from a Done card): saves it into
            // Documents and opens it.
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Document.docx").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                let p = Path::new(&name);
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "docx".into());
                if !matches!(ext.as_str(), "docx" | "md" | "txt") { return Err(format!("Writer can't open .{ext} files yet")) }
                let bytes = crate::net::get_bytes(url)?;
                let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Document".into());
                // Same name and same bytes = the same document: open it, don't copy again.
                let same = self.inside("Documents").join(format!("{}.{ext}", safe_stem(&stem)));
                let path = if std::fs::read(&same).is_ok_and(|b| b == bytes) { same } else { self.unique("Documents", &stem, &ext) };
                if !path.exists() { if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); } std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.doc = None;
                self.open_rel(&rel)?;
                (json!({ "open": "writer", "path": rel }), true)
            }
            // "Ask Joy" on the open document: Joy gets the request and the document's name.
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to change")?;
                let o = self.doc.as_ref().ok_or("Open a document first")?;
                (json!({ "ask": format!("In my document \"{}\" (Writer, path {}): {req}", Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), o.rel) }), false)
            }
            m => return Err(format!("Writer can't '{m}'")),
        })
    }

    pub fn view(&self) -> WriterView {
        let kinds = Kind::ALL.iter().map(|k| (k.id().to_string(), k.label().to_string())).collect();
        let open = self.doc.as_ref().map(|o| {
            let mut blocks = Vec::new();
            let mut n = 0;
            for i in 0..o.doc.len() {
                let b = match o.doc.shown(i) {
                    Shown::Para { kind, spans, locked } => {
                        n = if kind == Kind::Number { n + 1 } else { 0 };
                        BlockView { i, kind: kind.id().into(), spans: spans.into_iter().map(|s| SpanView { t: s.text, b: s.bold, i: s.italic, u: s.underline }).collect(), rows: vec![], locked: locked.map(String::from), n }
                    }
                    Shown::Table { rows } => { n = 0; BlockView { i, kind: "table".into(), rows, ..Default::default() } }
                    Shown::Other => continue,
                };
                blocks.push(b);
            }
            let editing = o.editing.map(|(i, new)| {
                if new { EditView { i, text: String::new(), kind: "body".into(), new } }
                else {
                    match o.doc.shown(i) {
                        Shown::Para { kind, spans, .. } => EditView { i, text: docx::marked(&spans), kind: kind.id().into(), new },
                        _ => EditView { i, ..Default::default() },
                    }
                }
            });
            OpenDoc {
                name: Path::new(&o.rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                format: match o.doc.format { Format::Docx => "Word", Format::Markdown => "Markdown", Format::Text => "Text" }.into(),
                path: o.rel.clone(), blocks, editing, can_undo: !o.undo.is_empty(), words: o.doc.words(), ver: o.ver,
                saved: if o.saved > 0 { format!("Saved {}", say_when(o.saved)) } else { String::new() },
            }
        });
        let q = self.query.to_lowercase();
        let files = if open.is_some() { vec![] } else {
            self.documents().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(50)
                .map(|(p, m)| {
                    let rel = self.rel(&p);
                    DocRow {
                        name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(),
                        kind: p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(),
                        when: say_when(mtime(&m)), size: human(m.len()), path: rel,
                    }
                }).collect()
        };
        WriterView { query: self.query.clone(), files, open, error: self.error.clone(), kinds }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writer(name: &str) -> (Writer, PathBuf) {
        let d = std::env::temp_dir().join(format!("pine-writer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Documents")).unwrap();
        let mut w = Writer::default();
        w.set_root(d.clone());
        (w, d)
    }

    #[test]
    fn make_edit_undo_reopen() {
        let (mut w, root) = writer("flow");
        let r = w.handle("new", &json!({ "title": "Letter to Sam", "text": "# Letter to Sam\nDear Sam,\n- milk\n- eggs" })).unwrap().0;
        assert_eq!(r["made"], "Documents/Letter to Sam.docx");
        let v = w.view().open.unwrap();
        assert_eq!(v.blocks.iter().map(|b| b.kind.as_str()).collect::<Vec<_>>(), vec!["h1", "body", "bullet", "bullet"]);
        w.handle("set", &json!({ "i": 1, "text": "Dear **Sam**,", "kind": "body" })).unwrap();
        w.handle("add", &json!({ "text": "Love, Terry" })).unwrap();
        w.handle("style", &json!({ "paragraph": 1, "kind": "title" })).unwrap();
        assert_eq!(w.view().open.unwrap().blocks[0].kind, "title");
        w.handle("undo", &json!({})).unwrap();
        assert_eq!(w.view().open.unwrap().blocks[0].kind, "h1");
        // Saved on every change: a fresh open sees it.
        let d = Doc::open(&root.join("Documents/Letter to Sam.docx")).unwrap();
        assert_eq!(d.markdown(false), "# Letter to Sam\nDear **Sam**,\n- milk\n- eggs\nLove, Terry\n");
        w.handle("back", &json!({})).unwrap();
        assert!(w.view().open.is_none());
        assert_eq!(w.view().files[0].name, "Letter to Sam");
        let r = w.handle("read", &json!({ "query": "letter" })).unwrap().0;
        assert!(r["text"].as_str().unwrap().contains("[2] Dear **Sam**,"));
    }

    #[test]
    fn rewrite_keeps_pictures() {
        let (mut w, root) = writer("rewrite");
        let mut d = Doc::from_markdown("Intro\nOld words", Format::Docx);
        d.blocks.insert(1, r#"<w:p><w:r><w:drawing/></w:r></w:p>"#.into());
        d.save(&root.join("Documents/Pics.docx")).unwrap();
        w.handle("rewrite", &json!({ "query": "pics", "text": "# New intro\n[[2]]\nBetter words" })).unwrap();
        let v = w.view().open.unwrap();
        assert_eq!(v.blocks.iter().map(|b| (b.kind.as_str(), b.locked.is_some())).collect::<Vec<_>>(), vec![("h1", false), ("body", true), ("body", false)]);
    }

    #[test]
    fn new_paragraph_from_editor_and_markdown_files() {
        let (mut w, root) = writer("md");
        std::fs::write(root.join("Documents/todo.md"), "# Todo\n- a\n").unwrap();
        w.handle("open", &json!({ "path": "Documents/todo.md" })).unwrap();
        w.handle("add", &json!({ "i": 1 })).unwrap();
        assert!(w.view().open.unwrap().editing.unwrap().new);
        w.handle("put", &json!({ "i": 2, "text": "b", "kind": "bullet" })).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("Documents/todo.md")).unwrap(), "# Todo\n- a\n- b\n");
        w.handle("save_as_word", &json!({})).unwrap();
        assert!(root.join("Documents/todo.docx").is_file());
        assert!(w.handle("open", &json!({ "path": "../../etc/passwd" })).is_err());
    }
}
