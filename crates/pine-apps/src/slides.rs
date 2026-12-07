//! Slides: PowerPoint decks on the phone, no Office account needed. The
//! phone side of JoyCreate's Slides studio (DeckCraft).
//!
//! Opens .pptx files from the phone's Documents and Downloads and shows
//! every slide as PowerPoint lays it out (boxes, colors, font sizes,
//! pictures). Tap a text box to change its words; add, move and remove
//! slides. Every change is saved at once; Undo steps back. Joy makes decks
//! from an outline, reads and changes them through the same methods.
use crate::pptx::{Body, Deck};
use crate::writer::{human, import_picked, mtime, safe_stem, FOLDERS};
use crate::{arg_str, arg_u64, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DeckRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String, pub slides: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RunView { pub t: String, #[serde(default)] pub b: bool, #[serde(default)] pub i: bool, #[serde(default)] pub u: bool, pub color: Option<String> }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParaView { pub runs: Vec<RunView>, pub align: String, pub level: u32, pub bullet: Option<String>, /// Font size as a percent of the slide's width.
    pub size: f32 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BoxView {
    /// Tapping it edits it (its place in the slide), when it can be changed here.
    pub idx: Option<usize>,
    /// Percent of the slide.
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    /// text, pic, table, other
    pub kind: String,
    pub paras: Vec<ParaView>,
    pub fill: Option<String>,
    pub line: Option<String>,
    pub anchor: String,
    pub geom: String,
    /// Rounded corners: (percent of the box's width, of its height).
    pub radius: Option<(f32, f32)>,
    /// The picture's part in the deck (the screen asks for its bytes).
    pub img: Option<String>,
    pub rows: Vec<Vec<String>>,
    /// "Chart", "SmartArt"... for boxes the phone only marks.
    pub label: String,
    /// An empty placeholder: what to tap to fill it.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SlideView { pub n: usize, pub bg: String, pub boxes: Vec<BoxView>, pub title: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EditView { pub slide: usize, pub idx: usize, pub text: String, pub what: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenDeck {
    pub path: String,
    pub name: String,
    /// Slide height / width, in percent (56.25 for 16:9).
    pub ratio: f32,
    pub slides: Vec<SlideView>,
    pub editing: Option<EditView>,
    /// The slide whose tools show (0-based).
    pub cur: usize,
    pub can_undo: bool,
    pub ver: u64,
    pub saved: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SlidesView { pub query: String, pub files: Vec<DeckRow>, pub open: Option<OpenDeck>, pub error: Option<String> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Slides {
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    deck: Option<Open>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

#[derive(Debug)]
struct Open { rel: String, deck: Deck, undo: Vec<Vec<(String, Vec<u8>)>>, editing: Option<(usize, usize)>, cur: usize, ver: u64, saved: i64 }

pub fn is_deck(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pptx")) }

fn hint(ph: Option<&str>) -> Option<String> {
    Some(match ph? { "title" | "ctrTitle" => "Tap to add a title", "subTitle" => "Tap to add a subtitle", "body" | "obj" => "Tap to add text", _ => return None }.into())
}

impl Slides {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }
    pub fn inner(&self) -> bool { self.deck.is_some() }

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
                let name = e.file_name().to_string_lossy().into_owned();
                if m.is_file() && !name.starts_with('.') && !name.starts_with("~$") && is_deck(&p) { out.push((p, m)) }
            }
        }
        out.sort_by_key(|(_, m)| std::cmp::Reverse(mtime(m)));
        out
    }

    fn unique(&self, title: &str) -> PathBuf {
        let stem = safe_stem(title);
        let dir = self.inside("Documents");
        let _ = std::fs::create_dir_all(&dir);
        let mut p = dir.join(format!("{stem}.pptx"));
        let mut n = 2;
        while p.exists() { p = dir.join(format!("{stem} ({n}).pptx")); n += 1 }
        p
    }

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() && is_deck(&full) { return Ok(self.rel(&full)) }
            return Err(format!("There's no deck at {p}"));
        }
        let q = match arg_str(a, "query").or_else(|| arg_str(a, "name")) { Some(q) if !q.trim().is_empty() => q.trim().trim_end_matches(".pptx").to_lowercase(), _ => {
            return self.deck.as_ref().map(|o| o.rel.clone()).ok_or_else(|| "Which deck?".to_string())
        } };
        let files = self.files();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        files.iter().find(|(p, _)| stem(p) == q)
            .or_else(|| files.iter().find(|(p, _)| stem(p).contains(&q)))
            .or_else(|| { let w: Vec<&str> = q.split_whitespace().collect(); files.iter().find(|(p, _)| { let s = stem(p); w.iter().all(|x| s.contains(x)) }) })
            .map(|(p, _)| self.rel(p))
            .ok_or_else(|| format!("No deck called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) -> Result<(), String> {
        if self.deck.as_ref().is_some_and(|o| o.rel == rel) { return Ok(()) }
        let deck = Deck::open(&self.inside(rel))?;
        self.deck = Some(Open { rel: rel.to_string(), deck, undo: Vec::new(), editing: None, cur: 0, ver: 0, saved: 0 });
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
        Ok(())
    }

    fn cur(&mut self) -> Result<&mut Open, String> { self.deck.as_mut().ok_or_else(|| "No deck is open. Open one first.".to_string()) }

    fn changed(&mut self, before: Vec<(String, Vec<u8>)>) -> Result<(), String> {
        let root = self.root.clone();
        let o = self.cur()?;
        o.undo.push(before);
        if o.undo.len() > 30 { o.undo.remove(0); }
        o.ver += 1;
        o.editing = None;
        o.deck.save(&root.join(&o.rel))?;
        o.saved = now_ms();
        Ok(())
    }

    /// Slide from `i` (0-based, the screen) or `slide` (1-based, Joy).
    fn slide_arg(o: &Open, a: &Value) -> Result<usize, String> {
        let n = arg_u64(a, "i").map(|i| i as usize).or_else(|| arg_u64(a, "slide").filter(|&s| s >= 1).map(|s| s as usize - 1)).unwrap_or(o.cur);
        if n < o.deck.len() { Ok(n) } else { Err(format!("The deck has {} slides", o.deck.len())) }
    }

    fn info(&self) -> Value {
        match &self.deck {
            Some(o) => json!({ "path": o.rel, "name": Path::new(&o.rel).file_name().map(|n| n.to_string_lossy().into_owned()), "slides": o.deck.len() }),
            None => json!(null),
        }
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        self.error = None;
        let r = self.handle_inner(method, a);
        if let Err(e) = &r { if a.get("ui") == Some(&json!(true)) { self.error = Some(e.clone()) } }
        r
    }

    fn handle_inner(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        // Joy names the deck: open it first.
        if matches!(method, "set" | "add_slide" | "move" | "remove_slide" | "read") && (arg_str(a, "path").is_some() || arg_str(a, "query").is_some_and(|q| !q.trim().is_empty())) {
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
            "new" | "create" => {
                let outline = arg_str(a, "outline").or_else(|| arg_str(a, "text")).unwrap_or("").to_string();
                let title = arg_str(a, "title").map(str::trim).filter(|t| !t.is_empty()).map(String::from)
                    .or_else(|| outline.lines().find(|l| !l.trim().is_empty()).map(|l| l.trim().trim_start_matches('#').trim().to_string()))
                    .unwrap_or_else(|| "Untitled deck".into());
                let outline = if outline.trim().is_empty() { format!("# {}", if arg_str(a, "title").is_some() { title.as_str() } else { "" }) }
                    else if !outline.trim_start().starts_with('#') { format!("# {title}\n{outline}") } else { outline };
                let deck = Deck::from_outline(&outline);
                let path = self.unique(&title);
                deck.save(&path)?;
                let rel = self.rel(&path);
                self.deck = None;
                self.open_rel(&rel)?;
                (json!({ "made": rel, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "slides": self.deck.as_ref().map(|o| o.deck.len()) }), true)
            }
            "open" => { let rel = self.find(a)?; self.open_rel(&rel)?; (self.info(), true) }
            "read" | "get" => {
                let rel = self.find(a)?;
                self.open_rel(&rel)?;
                let o = self.deck.as_ref().unwrap();
                (json!({ "path": o.rel, "slides": o.deck.len(), "text": o.deck.outline() }), true)
            }
            "back" | "close" => {
                match self.deck.as_mut() { Some(o) if o.editing.is_some() && method == "back" => o.editing = None, _ => self.deck = None }
                (json!({}), false)
            }
            "show" => { let o = self.cur()?; o.cur = Self::slide_arg(o, a)?; (json!({}), false) }
            "edit" => {
                let o = self.cur()?;
                let s = Self::slide_arg(o, a)?;
                let idx = arg_u64(a, "box").or_else(|| arg_u64(a, "idx")).ok_or("Which box?")? as usize;
                if !o.deck.shapes(s).iter().any(|b| b.idx == Some(idx) && b.editable()) { return Err("That part can't be changed on the phone yet. Ask Joy to change it on the PC.".into()) }
                o.editing = Some((s, idx));
                o.cur = s;
                (json!({}), false)
            }
            "set" => {
                let text = arg_str(a, "text").ok_or("missing 'text'")?.replace("\r\n", "\n");
                let o = self.cur()?;
                let s = Self::slide_arg(o, a)?;
                let idx = arg_u64(a, "box").or_else(|| arg_u64(a, "idx")).map(|v| v as usize)
                    .or_else(|| { let what = arg_str(a, "what").unwrap_or("body"); o.deck.shapes(s).into_iter().find(|b| b.editable() && b.ph.as_deref().is_some_and(|p| if what == "title" { p.contains("itle") && p != "subTitle" } else { !p.contains("itle") || p == "subTitle" })).and_then(|b| b.idx) })
                    .ok_or("Which box? (see slides.read)")?;
                let before = o.deck.snapshot();
                o.deck.set_text(s, idx, text.trim_end_matches('\n'))?;
                self.changed(before)?;
                (json!({ "slide": s + 1, "box": idx }), false)
            }
            "add_slide" => {
                let o = self.cur()?;
                let after = if a.get("after").is_some() { arg_u64(a, "after").map(|n| n as usize).filter(|&n| n >= 1).map(|n| n - 1) } else if arg_u64(a, "i").is_some() { Some(Self::slide_arg(o, a)?) } else { o.deck.len().checked_sub(1) };
                let title = arg_str(a, "title").unwrap_or("").to_string();
                let body = arg_str(a, "text").or_else(|| arg_str(a, "body")).unwrap_or("").lines().map(|l| l.trim_end().strip_prefix("- ").map(String::from).unwrap_or_else(|| l.trim_end().to_string())).collect::<Vec<_>>().join("\n");
                let before = o.deck.snapshot();
                let n = o.deck.add_slide(after, &title, &body, false)?;
                o.cur = n;
                self.changed(before)?;
                let o = self.cur()?;
                // A new empty slide from the screen starts with its title in the editor.
                if title.is_empty() && body.is_empty() && a.get("ui") == Some(&json!(true)) {
                    if let Some(t) = o.deck.shapes(n).into_iter().find(|b| b.editable()) { o.editing = Some((n, t.idx.unwrap())) }
                }
                (json!({ "added": n + 1, "slides": o.deck.len() }), false)
            }
            "move" => {
                let o = self.cur()?;
                let s = Self::slide_arg(o, a)?;
                let to = match (arg_str(a, "dir"), arg_u64(a, "to")) {
                    (Some("up"), _) => s.checked_sub(1).ok_or("It's already the first slide")?,
                    (Some("down"), _) => if s + 1 < o.deck.len() { s + 1 } else { return Err("It's already the last slide".into()) },
                    (_, Some(t)) if t >= 1 => (t as usize - 1).min(o.deck.len() - 1),
                    _ => return Err("Move it where? (up, down, or to a slide number)".into()),
                };
                let before = o.deck.snapshot();
                o.deck.move_slide(s, to)?;
                o.cur = to;
                self.changed(before)?;
                (json!({ "moved": s + 1, "to": to + 1 }), false)
            }
            "remove_slide" => {
                let o = self.cur()?;
                let s = Self::slide_arg(o, a)?;
                let before = o.deck.snapshot();
                o.deck.remove_slide(s)?;
                o.cur = s.min(o.deck.len().saturating_sub(1));
                self.changed(before)?;
                (json!({ "removed": s + 1 }), false)
            }
            "undo" => {
                let root = self.root.clone();
                let o = self.cur()?;
                let prev = o.undo.pop().ok_or("Nothing to undo")?;
                o.deck.restore(prev);
                o.editing = None;
                o.cur = o.cur.min(o.deck.len().saturating_sub(1));
                o.ver += 1;
                o.deck.save(&root.join(&o.rel))?;
                (json!({}), false)
            }
            // A picture's bytes, for the screen.
            "image" => {
                let o = self.deck.as_ref().ok_or("No deck is open")?;
                let part = arg_str(a, "part").ok_or("missing 'part'")?;
                if !part.starts_with("ppt/media/") { return Err("Not a picture".into()) }
                let b = o.deck.part(part).ok_or("That picture isn't in the deck")?;
                let ext = part.rsplit('.').next().unwrap_or("").to_lowercase();
                let mime = match ext.as_str() { "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "svg" => "image/svg+xml", "webp" => "image/webp", "bmp" => "image/bmp", _ => return Err(format!("The phone can't show .{ext} pictures")) };
                if b.len() > 12 << 20 { return Err("That picture is too big to show".into()) }
                (json!({ "b64": crate::pdf::base64(b), "mime": mime }), false)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.deck.as_ref().is_some_and(|o| o.rel == rel) { self.deck = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked(&self.root, a, is_deck)?;
                self.deck = None;
                self.open_rel(&rel)?;
                (json!({ "open": "slides", "path": rel }), true)
            }
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Deck.pptx").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                if !is_deck(Path::new(&name)) { return Err("Slides opens .pptx files".into()) }
                let bytes = crate::net::get_bytes(url)?;
                let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Deck".into());
                let same = self.inside("Documents").join(format!("{}.pptx", safe_stem(&stem)));
                let path = if std::fs::read(&same).is_ok_and(|b| b == bytes) { same } else { self.unique(&stem) };
                if !path.exists() { if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); } std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.deck = None;
                self.open_rel(&rel)?;
                (json!({ "open": "slides", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.deck.as_ref().ok_or("Open a deck first")?;
                (json!({ "ask": format!("In my slide deck \"{}\" (Slides, path {}, showing slide {}): {req}", Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), o.rel, o.cur + 1) }), false)
            }
            m => return Err(format!("Slides can't '{m}'")),
        })
    }

    pub fn view(&self) -> SlidesView {
        let open = self.deck.as_ref().map(|o| {
            let d = &o.deck;
            let width_pt = (d.cx / 12700.0) as f32;
            let slides = (0..d.len()).map(|i| SlideView {
                n: i + 1, bg: d.background(i), title: d.title(i),
                boxes: d.shapes(i).into_iter().map(|s| {
                    let editable = s.editable();
                    let (kind, img, rows, label) = match &s.body {
                        Body::Text => ("text", None, vec![], String::new()),
                        Body::Picture(p) => ("pic", Some(p.clone()), vec![], String::new()),
                        Body::Table(r) => ("table", None, r.clone(), String::new()),
                        Body::Other(l) => ("other", None, vec![], l.clone()),
                    };
                    let empty = s.text().trim().is_empty();
                    BoxView {
                        idx: if editable { s.idx } else { None },
                        x: (s.x * 100.0) as f32, y: (s.y * 100.0) as f32, w: (s.w * 100.0) as f32, h: (s.h * 100.0) as f32,
                        kind: kind.into(),
                        paras: s.paras.iter().map(|p| ParaView {
                            runs: p.runs.iter().map(|r| RunView { t: r.t.clone(), b: r.b, i: r.i, u: r.u, color: r.color.clone() }).collect(),
                            align: p.align.clone(), level: p.level, bullet: p.bullet.clone(), size: (p.size as f32 / width_pt * 100.0),
                        }).collect(),
                        fill: s.fill.clone(), line: s.line.clone(), anchor: s.anchor.clone(), geom: s.geom.clone(), img,
                        radius: match s.geom.as_str() {
                            "roundRect" if s.w > 0.0 && s.h > 0.0 => { let r = 0.1667 * (s.w * d.cx).min(s.h * d.cy); Some(((r / (s.w * d.cx) * 100.0) as f32, (r / (s.h * d.cy) * 100.0) as f32)) }
                            "ellipse" => Some((50.0, 50.0)),
                            _ => None,
                        }, rows, label,
                        hint: if editable && empty { hint(s.ph.as_deref()) } else { None },
                    }
                }).filter(|b| !(b.kind == "text" && b.idx.is_none() && b.fill.is_none() && b.line.is_none() && b.paras.iter().all(|p| p.runs.iter().all(|r| r.t.trim().is_empty())))).collect(),
            }).collect();
            let editing = o.editing.and_then(|(s, idx)| {
                let sh = d.shapes(s).into_iter().find(|b| b.idx == Some(idx))?;
                // Sub-points as "- " (tabs before it for deeper ones): easy to type on a phone.
                let text = sh.paras.iter().map(|p| if p.level == 0 { p.text() } else { format!("{}- {}", "\t".repeat(p.level as usize - 1), p.text()) }).collect::<Vec<_>>().join("\n");
                let what = match sh.ph.as_deref() { Some("title" | "ctrTitle") => "Title", Some("subTitle") => "Subtitle", Some(_) => "Text", None => "Text box" }.to_string();
                Some(EditView { slide: s, idx, text: if sh.text().trim().is_empty() { String::new() } else { text }, what })
            });
            OpenDeck {
                path: o.rel.clone(), name: Path::new(&o.rel).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                ratio: (d.cy / d.cx * 100.0) as f32, slides, editing, cur: o.cur, can_undo: !o.undo.is_empty(), ver: o.ver,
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
                    DeckRow {
                        name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(),
                        when: say_when(mtime(&m)), size: human(m.len()), path: rel, slides: String::new(),
                    }
                }).collect()
        };
        SlidesView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slides(name: &str) -> (Slides, PathBuf) {
        let d = std::env::temp_dir().join(format!("pine-slides-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Documents")).unwrap();
        let mut s = Slides::default();
        s.set_root(d.clone());
        (s, d)
    }

    #[test]
    fn make_edit_move_undo() {
        let (mut s, root) = slides("flow");
        let r = s.handle("new", &json!({ "title": "Trip", "outline": "# Trip\nMarch\n# Plan\n- Flights\n- Hotel" })).unwrap().0;
        assert_eq!(r["made"], "Documents/Trip.pptx");
        let v = s.view().open.unwrap();
        assert_eq!(v.slides.len(), 2);
        assert!((v.ratio - 56.25).abs() < 0.01);
        assert_eq!(v.slides[1].title, "Plan");
        let body = v.slides[1].boxes.iter().find(|b| b.paras.first().is_some_and(|p| p.runs.first().is_some_and(|r| r.t == "Flights"))).unwrap();
        assert!(body.idx.is_some() && body.paras[0].bullet.is_some() && body.paras[0].size > 1.0);
        s.handle("edit", &json!({ "i": 1, "box": body.idx })).unwrap();
        let e = s.view().open.unwrap().editing.unwrap();
        assert_eq!((e.text.as_str(), e.what.as_str()), ("Flights\nHotel", "Text"));
        s.handle("set", &json!({ "i": 1, "box": body.idx, "text": "Flights\nHotel\n\tby the river" })).unwrap();
        assert!(s.view().open.unwrap().editing.is_none());
        s.handle("set", &json!({ "slide": 2, "what": "title", "text": "The plan" })).unwrap();
        s.handle("add_slide", &json!({ "title": "Budget", "text": "- 1200" })).unwrap();
        s.handle("move", &json!({ "slide": 3, "dir": "up" })).unwrap();
        let titles = |s: &Slides| s.view().open.unwrap().slides.iter().map(|x| x.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&s), vec!["Trip", "Budget", "The plan"]);
        // Saved each time: the file on disk says the same.
        let d = Deck::open(&root.join("Documents/Trip.pptx")).unwrap();
        assert_eq!((0..3).map(|i| d.title(i)).collect::<Vec<_>>(), vec!["Trip", "Budget", "The plan"]);
        s.handle("undo", &json!({})).unwrap();
        assert_eq!(titles(&s), vec!["Trip", "The plan", "Budget"]);
        s.handle("remove_slide", &json!({ "slide": 3 })).unwrap();
        assert_eq!(titles(&s), vec!["Trip", "The plan"]);
        let r = s.handle("read", &json!({ "query": "trip" })).unwrap().0;
        assert!(r["text"].as_str().unwrap().contains("by the river"));
        s.handle("back", &json!({})).unwrap();
        assert_eq!(s.view().files[0].name, "Trip");
        assert!(s.handle("open", &json!({ "path": "../../etc/passwd" })).is_err());
    }
}
