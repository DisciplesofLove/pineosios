//! Files: browse the phone's folders, read text files, make folders.
//! Everything stays inside one root (home on the PinePhone, the app's own
//! folder on Android/iOS).
use crate::{arg_str, say_when};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry { pub name: String, pub path: String, pub dir: bool, pub size: String, pub when: String, pub kind: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Preview { pub name: String, pub path: String, pub size: String, pub kind: String, pub text: Option<String> }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FilesView { pub root: String, pub path: String, pub crumbs: Vec<(String, String)>, pub entries: Vec<Entry>, pub preview: Option<Preview>, pub error: Option<String> }

pub struct Files { root: PathBuf, cwd: String, preview: Option<String> }

pub fn root_dir(data: &Path) -> PathBuf {
    if let Some(d) = std::env::var_os("PINEOS_FILES") { return d.into() }
    if std::env::var_os("PINEOS_RUNTIME").is_none() {
        if let Some(h) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_dir() && h != Path::new("/")) { return h }
    }
    data.parent().unwrap_or(data).join("Files")
}

fn human(n: u64) -> String {
    match n {
        n if n < 1024 => format!("{n} B"),
        n if n < 1024 * 1024 => format!("{:.0} KB", n as f64 / 1024.0),
        n if n < 1024 * 1024 * 1024 => format!("{:.1} MB", n as f64 / 1048576.0),
        n => format!("{:.1} GB", n as f64 / 1073741824.0),
    }
}

fn kind(name: &str, dir: bool) -> &'static str {
    if dir { return "folder" }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "svg" => "image",
        "mp3" | "ogg" | "wav" | "flac" | "m4a" | "opus" => "audio",
        "mp4" | "mkv" | "webm" | "mov" => "video",
        "pdf" => "pdf",
        "zip" | "gz" | "tar" | "xz" | "7z" => "archive",
        "txt" | "md" | "json" | "toml" | "yaml" | "yml" | "csv" | "log" | "rs" | "py" | "js" | "sh" | "conf" | "ini" | "html" | "css" | "xml" => "text",
        _ => "file",
    }
}

/// Largest file copied to or from the PC in one go.
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;

/// Where a file without a folder goes: pictures in Pictures, music in Music...
fn default_folder(name: &str) -> &'static str {
    match kind(name, false) {
        "image" | "video" => "Pictures",
        "audio" => "Music",
        _ => "Documents",
    }
}

/// One file in the index the phone sends to the PC.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Indexed { pub id: String, pub path: String, pub name: String, pub kind: String, pub bytes: u64, pub at: i64 }

impl Files {
    /// Every file under the root (hidden folders left out), newest first, up to `limit`.
    pub fn index(&self, limit: usize) -> Vec<Indexed> {
        let mut out = Vec::new();
        let mut stack = vec![(self.root.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "node_modules" || name == "target" { continue }
                let Ok(md) = e.metadata() else { continue };
                if md.is_dir() { if depth < 6 { stack.push((e.path(), depth + 1)) } continue }
                let at = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
                let path = self.rel(&e.path());
                out.push(Indexed { id: path.clone(), kind: kind(&name, false).into(), name, path, bytes: md.len(), at });
                if out.len() >= limit * 4 { break }
            }
        }
        out.sort_by(|a, b| b.at.cmp(&a.at));
        out.truncate(limit);
        out
    }

    pub fn new(data: &Path) -> Self {
        let root = root_dir(data);
        if !root.exists() {
            for d in ["Documents", "Pictures", "Downloads", "Music"] { let _ = std::fs::create_dir_all(root.join(d)); }
        }
        Files { root, cwd: String::new(), preview: None }
    }

    /// A path inside the root; ".." and absolute paths can't climb out.
    fn inside(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in Path::new(rel.trim_start_matches('/')).components() {
            if let Component::Normal(s) = c { p.push(s) }
        }
        p
    }

    fn rel(&self, p: &Path) -> String { p.strip_prefix(&self.root).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default() }

    fn join(&self, name: &str) -> String { if self.cwd.is_empty() { name.into() } else { format!("{}/{name}", self.cwd) } }

    pub fn inner(&self) -> bool { self.preview.is_some() || !self.cwd.is_empty() }

    fn list(&self, rel: &str) -> Result<Vec<Entry>, String> {
        let dir = self.inside(rel);
        let mut v: Vec<Entry> = std::fs::read_dir(&dir).map_err(|e| format!("Can't open {}: {e}", if rel.is_empty() { "this folder" } else { rel }))?
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let md = e.metadata().ok();
                let dir = md.as_ref().is_some_and(|m| m.is_dir());
                let when = md.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| say_when(d.as_millis() as i64)).unwrap_or_default();
                let size = if dir { std::fs::read_dir(e.path()).map(|r| format!("{} items", r.count())).unwrap_or_default() } else { md.map(|m| human(m.len())).unwrap_or_default() };
                Entry { path: self.rel(&e.path()), kind: kind(&name, dir).into(), name, dir, size, when }
            }).collect();
        v.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(v)
    }

    fn read(&self, rel: &str) -> Result<(String, u64, Option<String>), String> {
        let p = self.inside(rel);
        let md = std::fs::metadata(&p).map_err(|e| format!("Can't open {rel}: {e}"))?;
        if md.is_dir() { return Err(format!("{rel} is a folder")) }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = if md.len() <= 256 * 1024 {
            std::fs::read(&p).ok().and_then(|b| String::from_utf8(b).ok()).map(|s| if s.chars().count() > 20_000 { s.chars().take(20_000).collect::<String>() + "\n…" } else { s })
        } else { None };
        Ok((name, md.len(), text))
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let path = arg_str(a, "path").unwrap_or("").to_string();
        Ok(match method {
            "list" => {
                let rel = if a.get("path").is_some() { path } else { self.cwd.clone() };
                let v = self.list(&rel)?;
                (json!(v.iter().map(|e| json!({ "name": e.name, "folder": e.dir, "size": e.size })).collect::<Vec<_>>()), false)
            }
            "open" => {
                if self.inside(&path).is_dir() { self.cwd = self.rel(&self.inside(&path)); self.preview = None } else { self.read(&path)?; self.preview = Some(path) }
                (json!({}), false)
            }
            "cd" => { self.cwd = self.rel(&self.inside(&path)); self.preview = None; (json!({}), false) }
            "up" | "back" => {
                if self.preview.take().is_none() {
                    self.cwd = Path::new(&self.cwd).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                }
                (json!({}), false)
            }
            "read" => {
                let (name, size, text) = self.read(&path)?;
                (json!({ "name": name, "size": human(size), "text": text.map(|t| t.chars().take(4000).collect::<String>()) }), false)
            }
            "mkdir" => {
                let name = arg_str(a, "name").map(str::trim).filter(|n| !n.is_empty() && !n.contains('/')).ok_or("Give the folder a name")?;
                let p = self.inside(&self.join(name));
                std::fs::create_dir_all(&p).map_err(|e| format!("Couldn't make {name}: {e}"))?;
                (json!({ "made": self.rel(&p) }), false)
            }
            "write" => {
                let name = arg_str(a, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or("What should the file be called?")?;
                let rel = if name.contains('/') { name.to_string() } else { format!("{}/{name}", default_folder(name)) };
                let p = self.inside(&rel);
                if p.exists() && a.get("overwrite") != Some(&json!(true)) { return Err(format!("{rel} already exists")) }
                if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
                // `data` is the file itself as base64 (any file: a PDF, a photo,
                // a deck); `text` is plain text.
                let bytes = match arg_str(a, "data") {
                    Some(b) => crate::b64::decode(b).ok_or("The file's data isn't valid base64")?,
                    None => arg_str(a, "text").unwrap_or("").as_bytes().to_vec(),
                };
                if bytes.len() as u64 > MAX_BYTES { return Err("Files over 20 MB can't be copied this way".into()) }
                std::fs::write(&p, &bytes).map_err(|e| format!("Couldn't save {rel}: {e}"))?;
                if a.get("open") == Some(&json!(true)) { self.preview = Some(rel.clone()); self.cwd = Path::new(&rel).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(); }
                (json!({ "saved": rel, "bytes": bytes.len() }), false)
            }
            "get" => {
                // The whole file as base64, for copying it to the PC.
                let p = self.inside(&path);
                let md = std::fs::metadata(&p).map_err(|e| format!("Can't open {path}: {e}"))?;
                if md.is_dir() { return Err(format!("{path} is a folder")) }
                if md.len() > MAX_BYTES { return Err(format!("{path} is over 20 MB")) }
                let bytes = std::fs::read(&p).map_err(|e| format!("Can't read {path}: {e}"))?;
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (json!({ "name": name, "path": self.rel(&p), "bytes": bytes.len(), "data": crate::b64::encode(&bytes) }), false)
            }
            "index" => (json!(self.index(a.get("limit").and_then(Value::as_u64).unwrap_or(3000) as usize)), false),
            "delete" => {
                let p = self.inside(&path);
                if p == self.root { return Err("Can't delete the top folder".into()) }
                if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }.map_err(|e| format!("Couldn't delete {path}: {e}"))?;
                self.preview = None;
                (json!({ "deleted": path }), false)
            }
            m => return Err(format!("Files can't '{m}'")),
        })
    }

    pub fn view(&self) -> FilesView {
        let root = self.root.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| n != "Files").map(|_| "Home".to_string()).unwrap_or_else(|| "Files".into());
        let mut crumbs = vec![(root.clone(), String::new())];
        let mut acc = String::new();
        for part in self.cwd.split('/').filter(|p| !p.is_empty()) {
            acc = if acc.is_empty() { part.into() } else { format!("{acc}/{part}") };
            crumbs.push((part.into(), acc.clone()));
        }
        let (entries, error) = match self.list(&self.cwd) { Ok(e) => (e, None), Err(e) => (vec![], Some(e)) };
        let preview = self.preview.as_ref().and_then(|p| self.read(p).ok().map(|(name, size, text)| Preview { kind: kind(&name, false).into(), name, path: p.clone(), size: human(size), text }));
        FilesView { root, path: self.cwd.clone(), crumbs, entries, preview, error }
    }
}

/// Saves a file that came from the owner's PC (something ATOM made) into
/// the phone's Files: pictures and videos in Pictures, music in Music, the
/// rest in Documents. A file already there with the same name and the same
/// bytes is kept as it is (said once, not copied twice); another file with
/// that name gets " (2)", " (3)"... Returns the path inside Files.
pub fn save_from_pc(root: &Path, name: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() as u64 > MAX_BYTES { return Err("It's over 20 MB, so it stays on your PC.".into()) }
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let clean: String = base.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    let clean = if clean.is_empty() { "file".to_string() } else { clean };
    let folder = default_folder(&clean);
    let dir = root.join(folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {folder}: {e}"))?;
    let (stem, ext) = match clean.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")), _ => (clean.clone(), String::new()) };
    let mut n = 1;
    loop {
        let file = if n == 1 { clean.clone() } else { format!("{stem} ({n}){ext}") };
        let p = dir.join(&file);
        match std::fs::read(&p) {
            Ok(old) if old == bytes => return Ok(format!("{folder}/{file}")),
            Ok(_) => n += 1,
            Err(_) if p.exists() => n += 1,
            Err(_) => {
                std::fs::write(&p, bytes).map_err(|e| format!("Couldn't save {file}: {e}"))?;
                return Ok(format!("{folder}/{file}"));
            }
        }
        if n > 500 { return Err("Too many files with that name".into()) }
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;

    #[test]
    fn files_from_the_pc_go_to_their_folder_once() {
        let root = std::env::temp_dir().join(format!("pine-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(save_from_pc(&root, "Flower plan.docx", b"one").unwrap(), "Documents/Flower plan.docx");
        // Same bytes again: kept, not copied.
        assert_eq!(save_from_pc(&root, "Flower plan.docx", b"one").unwrap(), "Documents/Flower plan.docx");
        // A different file with that name.
        assert_eq!(save_from_pc(&root, "Flower plan.docx", b"two").unwrap(), "Documents/Flower plan (2).docx");
        assert_eq!(save_from_pc(&root, "C:\\x\\logo.png", b"img").unwrap(), "Pictures/logo.png");
        assert_eq!(save_from_pc(&root, "../a?.mp3", b"m").unwrap(), "Music/a_.mp3");
        assert!(save_from_pc(&root, "big.pdf", &vec![0u8; (MAX_BYTES + 1) as usize]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
