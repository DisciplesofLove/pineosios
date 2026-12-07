//! .designcraft files (DesignCraft, JoyCreate's Page Layout engine): a zip
//! in the ODF style. `mimetype` comes first and is stored; `document.json`
//! holds the whole document (spreads of pages, items placed on them, stories
//! of text, swatches, styles); `assets/<id>.png` are placed pictures;
//! `preview.png` is a picture of page 1.
//!
//! Read here: pages with their shapes (paths with fills and strokes), text
//! frames (the story's text, with its paragraph and character sizes, colors,
//! bold and italic) and picture frames. Changed here: the text of a story.
//! Everything else in the file is kept as it was, entry for entry.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(test)]
use serde_json::Map;
use std::io::{Read, Write};
use std::path::Path;

pub const MIME: &str = "application/vnd.designcraft+zip";

/// One entry of the zip: name, bytes, and whether it was stored (not compressed).
type Part = (String, Vec<u8>, bool);

pub struct Design {
    parts: Vec<Part>,
    pub doc: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Run { pub t: String, #[serde(default)] pub b: bool, #[serde(default)] pub i: bool, pub color: Option<String>, /// Points.
    pub size: f32 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Para { pub runs: Vec<Run>, pub align: String, /// Points of space above and below.
    pub before: f32, pub after: f32 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// shape, text or pic
    pub kind: String,
    /// Its outline, as SVG path data in points on the page.
    pub d: String,
    /// Its box on the page, in points.
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub weight: f32,
    pub opacity: f32,
    /// Text frames: the story and its paragraphs (only the story's first frame has them).
    pub story: Option<u64>,
    pub paras: Vec<Para>,
    pub inset: [f32; 4],
    /// Threaded text: how much of the story (points down) the frames before this one hold.
    pub skip: f32,
    pub valign: String,
    /// Picture frames: the asset, and where the whole picture sits (points on the page).
    pub asset: Option<u64>,
    pub pic: [f32; 4],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Page { pub w: f32, pub h: f32, pub items: Vec<Item> }

fn f(v: &Value) -> f32 { v.as_f64().unwrap_or(0.0) as f32 }

/// An affine transform [a b c d e f]: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy)]
struct Xf([f32; 6]);
impl Xf {
    fn of(v: &Value) -> Xf {
        let a = v.as_array().map(|a| a.iter().map(f).collect::<Vec<_>>()).unwrap_or_default();
        if a.len() == 6 { Xf([a[0], a[1], a[2], a[3], a[4], a[5]]) } else { Xf([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) }
    }
    fn at(&self, p: (f32, f32)) -> (f32, f32) { let m = self.0; (m[0] * p.0 + m[2] * p.1 + m[4], m[1] * p.0 + m[3] * p.1 + m[5]) }
    fn then_shift(self, dx: f32, dy: f32) -> Xf { let mut m = self.0; m[4] -= dx; m[5] -= dy; Xf(m) }
}

fn pt(v: &Value) -> Option<(f32, f32)> { let a = v.as_array()?; Some((f(a.first()?), f(a.get(1)?))) }

fn hex(r: f32, g: f32, b: f32) -> String {
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02x}{:02x}{:02x}", c(r), c(g), c(b))
}

/// The paragraphs of a story's text: DesignCraft ends each with "\n".
pub fn split_paras(t: &str) -> Vec<&str> { t.split('\n').collect() }

impl Design {
    pub fn from_bytes(b: &[u8]) -> Result<Design, String> {
        let bad = || "This isn't a DesignCraft file PineOS can read (it may be damaged).".to_string();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|_| bad())?;
        let mut parts = Vec::new();
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|_| bad())?;
            if e.is_dir() { continue }
            let mut v = Vec::new();
            e.read_to_end(&mut v).map_err(|_| bad())?;
            parts.push((e.name().to_string(), v, e.compression() == zip::CompressionMethod::Stored));
        }
        let mime = parts.iter().find(|p| p.0 == "mimetype").map(|p| String::from_utf8_lossy(&p.1).trim().to_string()).unwrap_or_default();
        if !mime.contains("designcraft") { return Err(bad()) }
        let doc = parts.iter().find(|p| p.0 == "document.json").ok_or_else(bad)?;
        let doc: Value = serde_json::from_slice(&doc.1).map_err(|_| bad())?;
        if !doc.get("spreads").is_some_and(Value::is_array) { return Err(bad()) }
        Ok(Design { parts, doc })
    }

    pub fn open(p: &Path) -> Result<Design, String> {
        Design::from_bytes(&std::fs::read(p).map_err(|e| format!("Couldn't open it: {e}"))?)
    }

    /// The file again: every entry in its old order and compression, with
    /// document.json written from [`Design::doc`].
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let doc = serde_json::to_vec(&self.doc).map_err(|e| e.to_string())?;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let mut parts: Vec<&Part> = self.parts.iter().collect();
        // The mimetype goes first, stored, so other apps know the file at a glance.
        parts.sort_by_key(|p| p.0 != "mimetype");
        for (name, bytes, stored) in parts {
            let method = if *stored || name == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            z.start_file(name.as_str(), zip::write::SimpleFileOptions::default().compression_method(method)).map_err(|e| e.to_string())?;
            z.write_all(if name == "document.json" { &doc } else { bytes }).map_err(|e| e.to_string())?;
        }
        Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let b = self.to_bytes()?;
        let tmp = path.with_extension("designcraft.tmp");
        std::fs::write(&tmp, &b).map_err(|e| format!("Couldn't save: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("Couldn't save: {e}"))
    }

    pub fn title(&self) -> String { self.doc["title"].as_str().unwrap_or("").to_string() }

    /// A placed picture's bytes and type.
    pub fn asset(&self, id: u64) -> Option<(Vec<u8>, String)> {
        let a = &self.doc["assets"][id.to_string()];
        let mime = a["mime"].as_str().unwrap_or("image/png").to_string();
        let ext = mime.rsplit('/').next().unwrap_or("png").replace("jpeg", "jpg");
        let want = [format!("assets/{id}.{ext}"), format!("assets/{id}.png"), format!("assets/{id}.jpg")];
        self.parts.iter().find(|p| want.contains(&p.0) || p.0.starts_with(&format!("assets/{id}."))).map(|p| (p.1.clone(), mime))
    }

    /// A swatch by name (with its tint) as a CSS hex color; None for "[None]".
    pub fn color(&self, name: &str, tint: f32) -> Option<String> {
        let base = match name {
            "[None]" | "" => return None,
            "[Paper]" => (1.0, 1.0, 1.0),
            "[Black]" | "[Registration]" => (0.0, 0.0, 0.0),
            _ => {
                let sw = self.doc["swatches"].as_array().and_then(|a| a.iter().find(|s| s["name"] == name));
                let c = sw.map(|s| &s["value"]["color"]);
                match c {
                    Some(c) if c["model"] == "cmyk" => {
                        let (cy, m, y, k) = (f(&c["c"]), f(&c["m"]), f(&c["y"]), f(&c["k"]));
                        let n = |x: f32| if x > 1.0 { x / 100.0 } else { x };
                        ((1.0 - n(cy)) * (1.0 - n(k)), (1.0 - n(m)) * (1.0 - n(k)), (1.0 - n(y)) * (1.0 - n(k)))
                    }
                    Some(c) if c.get("r").is_some() => { let n = |x: f32| if x > 1.0 { x / 255.0 } else { x }; (n(f(&c["r"])), n(f(&c["g"])), n(f(&c["b"]))) }
                    Some(c) if c["model"] == "gray" || c.get("gray").is_some() => { let g = 1.0 - f(&c["gray"]); (g, g, g) }
                    _ => {
                        // "R=245 G=158 B=11", as DesignCraft names unnamed colors.
                        let num = |k: &str| name.split_whitespace().find_map(|w| w.strip_prefix(k)).and_then(|v| v.parse::<f32>().ok());
                        match (num("R="), num("G="), num("B=")) { (Some(r), Some(g), Some(b)) => (r / 255.0, g / 255.0, b / 255.0), _ => (0.0, 0.0, 0.0) }
                    }
                }
            }
        };
        let t = tint.clamp(0.0, 1.0);
        Some(hex(1.0 - (1.0 - base.0) * t, 1.0 - (1.0 - base.1) * t, 1.0 - (1.0 - base.2) * t))
    }

    fn style<'a>(&'a self, kind: &str, name: &str) -> Option<&'a Value> {
        let s = &self.doc["styles"][kind];
        match s {
            Value::Object(m) => m.get(name).or_else(|| m.values().find(|v| v["name"] == name)),
            Value::Array(a) => a.iter().find(|v| v["name"] == name),
            _ => None,
        }
    }

    /// A text property from a run, its character style, its paragraph and its
    /// paragraph style (following basedOn), in that order.
    fn prop<'a>(&'a self, run: Option<&'a Value>, para: Option<&'a Value>, keys: &[&str]) -> Option<&'a Value> {
        let mut chain: Vec<&Value> = Vec::new();
        // Local formatting is in "over"; then the style it names.
        if let Some(r) = run { chain.push(&r["over"]); chain.push(r); if let Some(n) = r["style"].as_str() { self.styled("character", n, &mut chain) } }
        if let Some(p) = para { chain.push(&p["over"]); chain.push(p); if let Some(n) = p["style"].as_str() { self.styled("paragraph", n, &mut chain) } }
        if let Some(n) = self.doc["styles"]["defaultParagraph"].as_str() { self.styled("paragraph", n, &mut chain) }
        if self.doc["styles"]["defaults"].is_object() { chain.push(&self.doc["styles"]["defaults"]) }
        for v in chain { for k in keys { if let Some(x) = v.get(*k).filter(|x| !x.is_null()) { return Some(x) } } }
        None
    }
    fn styled<'a>(&'a self, kind: &str, name: &str, out: &mut Vec<&'a Value>) {
        let mut n = name.to_string();
        for _ in 0..8 {
            let Some(s) = self.style(kind, &n) else { return };
            out.push(s);
            for k in ["chars", "para", "props"] { if let Some(p) = s.get(k).filter(|p| p.is_object()) { out.push(p) } }
            match s["basedOn"].as_str() { Some(b) if b != n => n = b.to_string(), _ => return }
        }
    }

    fn story_paras(&self, story: &Value) -> Vec<Para> {
        // Run lengths are in bytes (UTF-8); a paragraph's "\n" belongs to it.
        let text = story["text"].as_str().unwrap_or("");
        let fit = |mut i: usize| { i = i.min(text.len()); while !text.is_char_boundary(i) { i += 1 } i };
        let paras = story["paras"].as_array().cloned().unwrap_or_default();
        let chars = story["chars"].as_array().cloned().unwrap_or_default();
        // Character runs by length, over the whole story.
        let mut runs: Vec<(usize, usize, &Value)> = Vec::new();
        let mut at = 0;
        for c in &chars { let n = c["len"].as_u64().unwrap_or(0) as usize; runs.push((at, at + n, c)); at += n }
        let mut out = Vec::new();
        let (mut start, mut pi) = (0usize, 0usize);
        loop {
            let end = text[start..].find('\n').map(|k| start + k).unwrap_or(text.len());
            let pv = paras.get(pi).or(paras.last());
            let align = self.prop(None, pv, &["justification", "align", "alignment"]).and_then(Value::as_str).unwrap_or("left").to_lowercase();
            let before = self.prop(None, pv, &["spaceBefore"]).map(f).unwrap_or(0.0);
            let after = self.prop(None, pv, &["spaceAfter"]).map(f).unwrap_or(0.0);
            let mut p = Para { before, after, runs: Vec::new(), align: if align.contains("center") { "center".into() } else if align.contains("right") || align.contains("away") { "right".into() } else if align.contains("justif") || align.contains("full") { "justify".into() } else { "left".into() } };
            let mut i = start;
            while i < end {
                let r = runs.iter().find(|(a, b, _)| *a <= i && i < *b);
                let stop = fit(r.map(|(_, b, _)| (*b).min(end)).unwrap_or(end).max(i + 1));
                let rv = r.map(|(_, _, v)| *v);
                let fs = self.prop(rv, pv, &["fontStyle", "style_font", "font_style"]).and_then(Value::as_str).unwrap_or("").to_lowercase();
                let size = self.prop(rv, pv, &["pointSize", "size", "fontSize"]).map(f).filter(|s| *s > 0.0).unwrap_or(12.0);
                let color = match self.prop(rv, pv, &["fillColor", "fill", "color"]) {
                    Some(Value::String(s)) => self.color(s, self.prop(rv, pv, &["fillTint"]).map(f).filter(|t| *t > 0.0).unwrap_or(1.0)),
                    Some(Value::Object(o)) => o.get("swatch").and_then(Value::as_str).and_then(|s| self.color(s, o.get("tint").map(f).unwrap_or(1.0))),
                    _ => Some("000000".into()),
                };
                let bold = fs.contains("bold") || fs.contains("black") || fs.contains("heavy") || self.prop(rv, pv, &["bold"]).and_then(Value::as_bool).unwrap_or(false);
                let ital = fs.contains("italic") || fs.contains("oblique") || self.prop(rv, pv, &["italic"]).and_then(Value::as_bool).unwrap_or(false);
                p.runs.push(Run { t: text[i..stop].to_string(), b: bold, i: ital, color, size });
                i = stop;
            }
            if p.runs.is_empty() {
                let size = self.prop(None, pv, &["pointSize", "size", "fontSize"]).map(f).filter(|s| *s > 0.0).unwrap_or(12.0);
                p.runs.push(Run { t: String::new(), b: false, i: false, color: None, size });
            }
            out.push(p);
            pi += 1;
            if end >= text.len() { break }
            start = end + 1;
        }
        out
    }

    fn item(&self, it: &Value, dx: f32, dy: f32, flow: bool) -> Option<Item> {
        if it["hidden"] == true { return None }
        let layer = it["layer"].as_u64();
        if let Some(l) = layer { if self.doc["layers"].as_array().is_some_and(|ls| ls.iter().any(|x| x["id"].as_u64() == Some(l) && x["visible"] == false)) { return None } }
        let xf = Xf::of(&it["xf"]).then_shift(dx, dy);
        let mut d = String::new();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut grow = |p: (f32, f32)| { x0 = x0.min(p.0); y0 = y0.min(p.1); x1 = x1.max(p.0); y1 = y1.max(p.1) };
        for sp in it["path"]["subpaths"].as_array().into_iter().flatten() {
            let an = sp["anchors"].as_array().cloned().unwrap_or_default();
            if an.is_empty() { continue }
            let get = |a: &Value, k: &str| pt(&a[k]).map(|p| xf.at(p));
            let first = get(&an[0], "p")?;
            grow(first);
            d.push_str(&format!("M{:.2} {:.2}", first.0, first.1));
            let n = an.len();
            let segs = if sp["closed"] == true { n } else { n - 1 };
            for k in 0..segs {
                let (a, b) = (&an[k], &an[(k + 1) % n]);
                let (pa, pb) = (get(a, "p")?, get(b, "p")?);
                grow(pb);
                match (get(a, "out"), get(b, "in")) {
                    (Some(c1), Some(c2)) if c1 != pa || c2 != pb => d.push_str(&format!("C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", c1.0, c1.1, c2.0, c2.1, pb.0, pb.1)),
                    (Some(c1), None) if c1 != pa => d.push_str(&format!("Q{:.2} {:.2} {:.2} {:.2}", c1.0, c1.1, pb.0, pb.1)),
                    (None, Some(c2)) if c2 != pb => d.push_str(&format!("Q{:.2} {:.2} {:.2} {:.2}", c2.0, c2.1, pb.0, pb.1)),
                    _ => d.push_str(&format!("L{:.2} {:.2}", pb.0, pb.1)),
                }
            }
            if sp["closed"] == true { d.push('Z') }
        }
        if d.is_empty() { return None }
        let paint = |v: &Value| v["swatch"].as_str().and_then(|s| self.color(s, v.get("tint").map(f).unwrap_or(1.0)));
        let mut item = Item {
            kind: "shape".into(), d, x: x0, y: y0, w: x1 - x0, h: y1 - y0,
            fill: paint(&it["fill"]), stroke: paint(&it["stroke"]),
            weight: it["stroke"]["weight"].as_f64().map(|w| w as f32).unwrap_or(1.0),
            opacity: it["opacity"].as_f64().map(|o| o as f32).unwrap_or(1.0),
            valign: "top".into(), ..Default::default()
        };
        let c = &it["content"];
        match c["type"].as_str() {
            Some("text") => {
                item.kind = "text".into();
                let sid = c["story"].as_u64();
                item.story = sid;
                let o = &c["options"];
                if let Some(a) = o["inset"].as_array() { for (k, v) in a.iter().take(4).enumerate() { item.inset[k] = f(v) } }
                item.valign = o["verticalJustification"].as_str().unwrap_or("top").to_lowercase();
                if let Some(sid) = sid {
                    let story = &self.doc["stories"][sid.to_string()];
                    item.paras = self.story_paras(story);
                    // A threaded story goes on from frame to frame: this frame
                    // shows it from where the frames before it are full.
                    if flow {
                        let me = it["id"].as_u64();
                        for fid in story["frames"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
                            if Some(fid) == me { break }
                            if let Some(h) = self.frame(fid).and_then(|fr| self.item(fr, 0.0, 0.0, false)).map(|i| i.h - i.inset[0] - i.inset[2]) { item.skip += h.max(0.0) }
                        }
                    }
                }
            }
            Some("graphic") => {
                item.kind = "pic".into();
                item.asset = c["asset"].as_u64();
                let gx = Xf::of(&c["xf"]).then_shift(dx, dy);
                let (w, h) = (c["size"][0].as_f64().unwrap_or(0.0) as f32, c["size"][1].as_f64().unwrap_or(0.0) as f32);
                let (a, b) = (gx.at((0.0, 0.0)), gx.at((w, h)));
                item.pic = [a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs(), (b.1 - a.1).abs()];
            }
            _ => {}
        }
        Some(item)
    }

    fn frame(&self, id: u64) -> Option<&Value> {
        self.doc["spreads"].as_array().into_iter().flatten().chain(self.doc["parents"].as_array().into_iter().flatten())
            .flat_map(|sp| sp["items"].as_array().into_iter().flatten())
            .find(|it| it["id"].as_u64() == Some(id))
    }

    /// Every page, in order, with what's on it (its parent page's items first).
    pub fn pages(&self) -> Vec<Page> {
        let mut out = Vec::new();
        let parents = self.doc["parents"].as_array().cloned().unwrap_or_default();
        for sp in self.doc["spreads"].as_array().into_iter().flatten() {
            let items = sp["items"].as_array().cloned().unwrap_or_default();
            let pages = sp["pages"].as_array().cloned().unwrap_or_default();
            let np = pages.len();
            for (k, pg) in pages.iter().enumerate() {
                let (w, h) = (pg["width"].as_f64().unwrap_or(612.0) as f32, pg["height"].as_f64().unwrap_or(792.0) as f32);
                let (px, py) = (f(&pg["x"]), f(&pg["y"]));
                let mut page = Page { w, h, items: Vec::new() };
                // The parent (master) page's items: headers, page backgrounds.
                if pg["showParentItems"] != false {
                    if let Some(par) = pg["parent"].as_u64().and_then(|id| parents.iter().find(|p| p["id"].as_u64() == Some(id))) {
                        let pp = par["pages"].as_array().cloned().unwrap_or_default();
                        if let Some(ppg) = pp.get(k.min(pp.len().saturating_sub(1))) {
                            let (qx, qy, qw) = (f(&ppg["x"]), f(&ppg["y"]), ppg["width"].as_f64().unwrap_or(w as f64) as f32);
                            for it in par["items"].as_array().into_iter().flatten() {
                                if let Some(i) = self.item(it, qx, qy, true) { if i.x + i.w / 2.0 >= 0.0 && i.x + i.w / 2.0 < qw { page.items.push(i) } }
                            }
                        }
                    }
                }
                for it in &items {
                    if let Some(i) = self.item(it, px, py, true) {
                        let cx = i.x + i.w / 2.0;
                        // On a spread of pages, an item belongs to the page its middle is on.
                        let on = np == 1 || (cx >= 0.0 && cx < w) || (k == 0 && cx < 0.0) || (k == np - 1 && cx >= w);
                        if on {
                            page.items.push(i);
                        }
                    }
                }
                out.push(page);
            }
        }
        out
    }

    /// Every story, for Joy and for editing: (id, text with paragraphs on lines).
    pub fn stories(&self) -> Vec<(u64, String)> {
        let mut v: Vec<(u64, String)> = self.doc["stories"].as_object().into_iter().flatten()
            .filter_map(|(k, s)| Some((k.parse().ok()?, split_paras(s["text"].as_str().unwrap_or("")).join("\n"))))
            .collect();
        v.sort_by_key(|s| s.0);
        v
    }

    /// New words for a story (paragraphs on lines). Paragraphs keep their
    /// styles by place; character runs are fitted to the new length.
    pub fn set_story(&mut self, id: u64, text: &str) -> Result<(), String> {
        let key = id.to_string();
        let story = self.doc["stories"].get_mut(&key).filter(|s| s.is_object()).ok_or("There's no such text on this page")?;
        let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let new: String = lines.join("\n");
        let old = story["text"].as_str().unwrap_or("").to_string();
        // What changed: the words the old and new text share at the start and the end stay put,
        // with their paragraph and character styles; the new words in between take the style
        // of where the change starts.
        let (ob, nb) = (old.as_bytes(), new.as_bytes());
        let mut pre = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(pre) || !new.is_char_boundary(pre) { pre -= 1 }
        let room = ob.len().min(nb.len()) - pre;
        let mut suf = ob.iter().rev().zip(nb.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(ob.len() - suf) || !new.is_char_boundary(nb.len() - suf) { suf -= 1 }
        let (olen, nlen) = (ob.len(), nb.len());
        let map = |pos: usize| if pos <= pre { pos } else if pos >= olen - suf { pos + nlen - olen } else { nlen - suf };
        let old_paras = story["paras"].as_array().cloned().unwrap_or_default();
        let fallback = old_paras.last().cloned().unwrap_or_else(|| json!({ "style": "[Basic Paragraph]" }));
        let at_old = |k: usize| old_paras.get(k).or(old_paras.last()).cloned().unwrap_or_else(|| fallback.clone());
        let first = old[..pre].matches('\n').count();
        let tail = old[olen - suf..].matches('\n').count();
        let (np, op) = (lines.len(), split_paras(&old).len());
        let paras: Vec<Value> = (0..np).map(|k| if k <= first { at_old(k) } else if k + tail >= np { at_old((op + k).saturating_sub(np)) } else { at_old(first) }).collect();
        let mut chars: Vec<Value> = Vec::new();
        let mut at = 0usize;
        for c in story["chars"].as_array().cloned().unwrap_or_default() {
            let n = c["len"].as_u64().unwrap_or(0) as usize;
            let (a, b) = (map(at), map((at + n).min(olen)));
            at += n;
            if b > a { let mut c = c.clone(); c["len"] = json!(b - a); chars.push(c) }
        }
        let have: usize = chars.iter().map(|c| c["len"].as_u64().unwrap_or(0) as usize).sum();
        if have < nlen {
            match chars.last_mut() { Some(c) => { let n = c["len"].as_u64().unwrap_or(0) as usize + nlen - have; c["len"] = json!(n) } None => chars.push(json!({ "len": nlen, "style": "[None]" })) }
        }
        let rev = story["rev"].as_u64().unwrap_or(0) + 1;
        let s = story.as_object_mut().expect("object");
        s.insert("text".into(), json!(new));
        s.insert("paras".into(), json!(paras));
        s.insert("chars".into(), json!(chars));
        s.insert("rev".into(), json!(rev));
        // "modified" in the file's own form: a date string or a number of seconds.
        let now = chrono::Utc::now();
        let m = match &self.doc["modified"] {
            Value::String(_) => Some(json!(now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))),
            Value::Number(n) if n.as_f64().unwrap_or(0.0) > 1e11 => Some(json!(now.timestamp_millis())),
            Value::Number(_) => Some(json!(now.timestamp())),
            _ => None,
        };
        if let (Some(m), Some(d)) = (m, self.doc.as_object_mut()) { d.insert("modified".into(), m); }
        Ok(())
    }

    /// A small test document: `pages` Letter pages, each with a blue box and
    /// a text frame; page n's story says `texts[n]`.
    #[cfg(test)]
    pub fn sample(texts: &[&str]) -> Vec<u8> {
        let mut spreads = Vec::new();
        let mut stories = Map::new();
        let mut id = 20;
        for (n, t) in texts.iter().enumerate() {
            let (frame, story, rect) = (id, id + 1, id + 2);
            id += 3;
            spreads.push(json!({ "id": 100 + n, "pages": [{ "id": 200 + n, "width": 612.0, "height": 792.0, "x": 0.0, "parent": 4, "showParentItems": true }], "items": [
                { "id": rect, "layer": 1, "shape": "rectangle", "path": { "subpaths": [{ "anchors": [{ "p": [36, 36] }, { "p": [576, 36] }, { "p": [576, 136] }, { "p": [36, 136] }], "closed": true }] }, "xf": [1, 0, 0, 1, 0, 0], "fill": { "swatch": "Sky", "tint": 1.0 }, "stroke": { "swatch": "[None]", "weight": 1 }, "opacity": 1.0, "content": { "type": "unassigned" } },
                { "id": frame, "layer": 1, "shape": "rectangle", "path": { "subpaths": [{ "anchors": [{ "p": [54, 160] }, { "p": [558, 160] }, { "p": [558, 400] }, { "p": [54, 400] }], "closed": true }] }, "xf": [1, 0, 0, 1, 0, 0], "fill": { "swatch": "[None]" }, "stroke": { "swatch": "[None]" }, "opacity": 1.0, "content": { "type": "text", "story": story, "options": { "inset": [0, 0, 0, 0], "verticalJustification": "top" } } },
            ] }));
            let n_chars = t.len();
            let paras: Vec<Value> = split_paras(t).iter().enumerate().map(|(k, _)| json!({ "style": if k == 0 { "Title" } else { "[Basic Paragraph]" } })).collect();
            stories.insert(story.to_string(), json!({ "id": story, "text": t, "paras": paras, "chars": [{ "len": n_chars, "style": "[None]" }], "frames": [frame], "rev": 1 }));
        }
        let doc = json!({ "title": "Test", "spreads": spreads, "parents": [{ "id": 4, "pages": [{ "id": 3, "width": 612.0, "height": 792.0, "x": 0.0 }], "items": [] }],
            "layers": [{ "id": 1, "name": "Layer 1", "visible": true }], "stories": stories,
            "styles": { "paragraph": { "[Basic Paragraph]": { "name": "[Basic Paragraph]", "pointSize": 12.0, "fillColor": "[Black]" }, "Title": { "name": "Title", "basedOn": "[Basic Paragraph]", "pointSize": 36.0, "fontStyle": "Bold", "justification": "center" } }, "character": {}, "defaults": {} },
            "swatches": [{ "name": "Sky", "value": { "kind": "color", "color": { "model": "rgb", "r": 0.2, "g": 0.4, "b": 0.8 } } }],
            "assets": {}, "nextId": id });
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("mimetype", stored).unwrap();
        z.write_all(MIME.as_bytes()).unwrap();
        z.start_file("meta.json", stored).unwrap();
        z.write_all(br#"{"format":"designcraft","version":2}"#).unwrap();
        z.start_file("document.json", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&serde_json::to_vec(&doc).unwrap()).unwrap();
        z.finish().unwrap().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pages_and_changes_text() {
        let b = Design::sample(&["Garden sale\nSaturday at 9", "Page two"]);
        let mut d = Design::from_bytes(&b).unwrap();
        let pages = d.pages();
        assert_eq!(pages.len(), 2);
        let p = &pages[0];
        assert_eq!((p.w, p.h), (612.0, 792.0));
        assert_eq!(p.items[0].kind, "shape");
        assert_eq!(p.items[0].fill.as_deref(), Some("3366cc"));
        assert_eq!(p.items[0].d, "M36.00 36.00L576.00 36.00L576.00 136.00L36.00 136.00L36.00 36.00Z");
        let t = &p.items[1];
        assert_eq!((t.kind.as_str(), t.x, t.y, t.w), ("text", 54.0, 160.0, 504.0));
        assert_eq!(t.paras.len(), 2);
        assert_eq!((t.paras[0].runs[0].t.as_str(), t.paras[0].runs[0].size, t.paras[0].runs[0].b, t.paras[0].align.as_str()), ("Garden sale", 36.0, true, "center"));
        assert_eq!((t.paras[1].runs[0].t.as_str(), t.paras[1].runs[0].size, t.paras[1].runs[0].b), ("Saturday at 9", 12.0, false));
        let sid = t.story.unwrap();
        d.set_story(sid, "Garden sale\nSunday at 10\nBring a bag").unwrap();
        let again = Design::from_bytes(&d.to_bytes().unwrap()).unwrap();
        let s = &again.doc["stories"][sid.to_string()];
        assert_eq!(s["text"], "Garden sale\nSunday at 10\nBring a bag");
        assert_eq!(s["paras"].as_array().unwrap().len(), 3);
        assert_eq!(s["chars"][0]["len"], 36);
        assert_eq!(s["rev"], 2);
        assert_eq!(again.stories().iter().find(|x| x.0 == sid).unwrap().1, "Garden sale\nSunday at 10\nBring a bag");
        // The zip keeps its shape: the mimetype first and stored.
        let z = zip::ZipArchive::new(std::io::Cursor::new(d.to_bytes().unwrap())).unwrap();
        assert_eq!(z.name_for_index(0), Some("mimetype"));
        let mut z = z;
        assert_eq!(z.by_index(0).unwrap().compression(), zip::CompressionMethod::Stored);
        assert!(Design::from_bytes(b"not a zip").is_err());
    }

    #[test]
    fn real_files() {
        let d = Design::from_bytes(include_bytes!("../testdata/two-pages.designcraft")).unwrap();
        let pages = d.pages();
        assert_eq!(pages.len(), 2);
        let t = pages[0].items.iter().find(|i| i.kind == "text").unwrap();
        assert_eq!(t.paras.len(), 2);
        assert_eq!(t.paras[0].runs[0].size, 12.0);
        let lead = &t.paras[1];
        assert_eq!(lead.runs.iter().map(|r| (r.t.as_str(), r.b, r.size)).collect::<Vec<_>>()[..2], [("One spring day a ", false, 18.0), ("small bird", true, 18.0)]);
        let green = pages[0].items.iter().find(|i| i.kind == "shape").unwrap();
        assert_eq!(green.fill.as_deref(), Some("2e7d32"));
        // Page 2 goes on with the same story, from below what page 1's frame holds.
        let t2 = pages[1].items.iter().find(|i| i.kind == "text").unwrap();
        assert_eq!((t2.story, t2.skip), (t.story, 106.0));
        let s = Design::from_bytes(include_bytes!("../testdata/sample.designcraft")).unwrap();
        let p = &s.pages()[0];
        let pic = p.items.iter().find(|i| i.kind == "pic").unwrap();
        assert_eq!(pic.pic, [300.0, 280.0, 240.0, 160.0]);
        assert!(s.asset(pic.asset.unwrap()).is_some_and(|(b, m)| b.starts_with(b"\x89PNG") && m == "image/png"));
        let oval = p.items.iter().find(|i| i.kind == "shape").unwrap();
        assert!(oval.d.contains('C') && oval.fill.as_deref() == Some("f59e0b"), "{oval:?}");
        assert_eq!(d.color("[Black]", 1.0).as_deref(), Some("000000"));
        assert_eq!(d.color("C=100 M=0 Y=0 K=0", 1.0).as_deref(), Some("00ffff"));
    }

    #[test]
    fn colors() {
        let d = Design::from_bytes(&Design::sample(&["x"])).unwrap();
        assert_eq!(d.color("[None]", 1.0), None);
        assert_eq!(d.color("[Paper]", 1.0).as_deref(), Some("ffffff"));
        assert_eq!(d.color("[Black]", 0.5).as_deref(), Some("808080"));
        assert_eq!(d.color("R=245 G=158 B=11", 1.0).as_deref(), Some("f59e0b"));
    }
}
