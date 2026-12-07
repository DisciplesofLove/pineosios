//! PowerPoint (.pptx) decks in pure Rust, for Slides: read every slide's
//! boxes (text, pictures, shapes) with their place, size, colors and font
//! sizes as PowerPoint draws them (following placeholders to the slide's
//! layout and master), change a box's text, and add, move or remove slides.
//! Only changed slides get new XML; every other part (pictures, charts,
//! notes, themes) is kept byte for byte.
use crate::docx::{attr, children, escape, find_elem, inner, read_zip, tag_name, unescape, write_zip};
use std::collections::HashMap;
use std::path::Path;

/// New decks start from python-pptx's default template (MIT), widened to 16:9.
const BLANK: &[u8] = include_bytes!("../assets/blank.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL_SLIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const REL_LAYOUT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run { pub t: String, pub b: bool, pub i: bool, pub u: bool, pub color: Option<String> }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Para {
    pub runs: Vec<Run>,
    /// l, ctr, r, just
    pub align: String,
    pub level: u32,
    pub bullet: Option<String>,
    /// Font size in points (after any shrink-to-fit).
    pub size: f64,
}

impl Para { pub fn text(&self) -> String { self.runs.iter().map(|r| r.t.as_str()).collect() } }

#[derive(Debug, Clone, PartialEq)]
pub enum Body { Text, Picture(String), Table(Vec<Vec<String>>), Other(String) }

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Its place in the slide's shape tree (top level); None inside a group.
    pub idx: Option<usize>,
    /// Place and size as fractions of the slide.
    pub x: f64, pub y: f64, pub w: f64, pub h: f64,
    pub body: Body,
    pub paras: Vec<Para>,
    pub fill: Option<String>,
    pub line: Option<String>,
    /// t, ctr, b
    pub anchor: String,
    /// The preset outline (rect, roundRect, ellipse...).
    pub geom: String,
    /// title, ctrTitle, subTitle, body... for placeholders.
    pub ph: Option<String>,
}

impl Shape {
    pub fn text(&self) -> String { self.paras.iter().map(Para::text).collect::<Vec<_>>().join("\n") }
    pub fn editable(&self) -> bool { self.idx.is_some() && self.body == Body::Text }
}

#[derive(Debug, Clone)]
pub struct Deck {
    parts: Vec<(String, Vec<u8>)>,
    /// Slide part names, in show order.
    pub slides: Vec<String>,
    pub cx: f64,
    pub cy: f64,
    colors: HashMap<String, String>,
}

/// `dir/target` with `..` worked out ("ppt/slides" + "../media/a.png" = "ppt/media/a.png").
fn resolve(dir: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') { return t.to_string() }
    let mut out: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for s in target.split('/') { match s { ".." => { out.pop(); } "." | "" => {} s => out.push(s) } }
    out.join("/")
}

fn rels_name(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}/_rels/{file}.rels").trim_start_matches('/').to_string()
}

fn num(s: Option<&str>) -> f64 { s.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) }

/// The first child element called `name` (direct child only).
fn child<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let i = inner(el);
    children(i).into_iter().map(|(s, e)| &i[s..e]).find(|c| tag_name(c) == name)
}

fn kids<'a>(el: &'a str, name: &str) -> Vec<&'a str> {
    let i = inner(el);
    children(i).into_iter().map(|(s, e)| &i[s..e]).filter(|c| tag_name(c) == name).collect()
}

fn path<'a>(el: &'a str, names: &[&str]) -> Option<&'a str> {
    let mut cur = el;
    for n in names { cur = child(cur, n)? }
    Some(cur)
}

/// (type, idx) of a placeholder shape.
fn ph_of(sp: &str) -> Option<(String, Option<String>)> {
    let nv = child(sp, "p:nvSpPr").or_else(|| child(sp, "p:nvPicPr")).or_else(|| child(sp, "p:nvGraphicFramePr"))?;
    let ph = path(nv, &["p:nvPr", "p:ph"])?;
    Some((attr(ph, "type").unwrap_or("body").to_string(), attr(ph, "idx").map(String::from)))
}

fn same_kind(a: &str, b: &str) -> bool {
    fn k(t: &str) -> &str { match t { "ctrTitle" | "title" => "title", "subTitle" | "body" | "obj" => "body", t => t } }
    k(a) == k(b)
}

/// One layer a shape takes its looks from: its own XML, then its layout's
/// matching placeholder, then the master's.
struct Chain<'a> { own: &'a str, layout: Option<&'a str>, master: Option<&'a str>, styles: Option<&'a str>, ph: Option<String>, font: Option<String> }

impl Deck {
    pub fn blank() -> Deck { Deck::from_bytes(BLANK).expect("template") }

    pub fn open(path: &Path) -> Result<Deck, String> {
        Deck::from_bytes(&std::fs::read(path).map_err(|e| format!("Couldn't open it: {e}"))?)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Deck, String> {
        let parts = read_zip(b).map_err(|_| "This isn't a PowerPoint file PineOS can read (it may be an old .ppt or damaged).".to_string())?;
        let mut d = Deck { parts, slides: Vec::new(), cx: 12192000.0, cy: 6858000.0, colors: HashMap::new() };
        let pres = d.text("ppt/presentation.xml").ok_or("This isn't a PowerPoint deck (no presentation part).")?;
        if let Some((s, e)) = find_elem(&pres, 0, "p:sldSz") { d.cx = num(attr(&pres[s..e], "cx")).max(1.0); d.cy = num(attr(&pres[s..e], "cy")).max(1.0); }
        let rels = d.rels("ppt/presentation.xml");
        if let Some((s, e)) = find_elem(&pres, 0, "p:sldIdLst") {
            for id in kids(&pres[s..e], "p:sldId") {
                if let Some(t) = attr(id, "r:id").and_then(|r| rels.iter().find(|x| x.0 == r)) { d.slides.push(t.2.clone()) }
            }
        }
        // Theme colors, through the master's color map.
        let theme = rels.iter().find(|r| r.1.ends_with("/theme")).map(|r| r.2.clone());
        let mut scheme = HashMap::new();
        if let Some(t) = theme.and_then(|t| d.text(&t)) {
            if let Some((s, e)) = find_elem(&t, 0, "a:clrScheme") {
                let cs = &t[s..e];
                let i = inner(cs);
                for (a, b) in children(i) {
                    let el = &i[a..b];
                    let name = tag_name(el).trim_start_matches("a:").to_string();
                    let v = find_elem(el, 0, "a:srgbClr").and_then(|(x, y)| attr(&el[x..y], "val").map(String::from))
                        .or_else(|| find_elem(el, 0, "a:sysClr").and_then(|(x, y)| attr(&el[x..y], "lastClr").map(String::from)));
                    if let Some(v) = v { scheme.insert(name, v); }
                }
            }
        }
        let mut map: Vec<(String, String)> = vec![("bg1".into(), "lt1".into()), ("tx1".into(), "dk1".into()), ("bg2".into(), "lt2".into()), ("tx2".into(), "dk2".into())];
        if let Some(m) = d.master_of_any() {
            if let Some((s, e)) = find_elem(&m, 0, "p:clrMap") {
                for k in ["bg1", "tx1", "bg2", "tx2"] { if let Some(v) = attr(&m[s..e], k) { map.retain(|x| x.0 != k); map.push((k.into(), v.into())) } }
            }
        }
        for (k, v) in scheme.clone() { d.colors.insert(k, v); }
        for (k, v) in map { if let Some(c) = scheme.get(&v) { d.colors.insert(k, c.clone()); } }
        Ok(d)
    }

    fn master_of_any(&self) -> Option<String> {
        self.parts.iter().find(|p| p.0.starts_with("ppt/slideMasters/slideMaster") && p.0.ends_with(".xml")).and_then(|p| String::from_utf8(p.1.clone()).ok())
    }

    pub fn part(&self, name: &str) -> Option<&[u8]> { self.parts.iter().find(|p| p.0 == name).map(|p| p.1.as_slice()) }

    fn text(&self, name: &str) -> Option<String> { self.part(name).and_then(|b| String::from_utf8(b.to_vec()).ok()) }

    fn put(&mut self, name: &str, s: String) {
        match self.parts.iter_mut().find(|p| p.0 == name) { Some(p) => p.1 = s.into_bytes(), None => self.parts.push((name.to_string(), s.into_bytes())) }
    }

    /// (id, type, resolved target) of a part's relationships.
    fn rels(&self, part: &str) -> Vec<(String, String, String)> {
        let Some(x) = self.text(&rels_name(part)) else { return vec![] };
        let dir = part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let mut out = Vec::new();
        let mut at = 0;
        while let Some((s, e)) = find_elem(&x, at, "Relationship") {
            at = e;
            let el = &x[s..e];
            if attr(el, "TargetMode") == Some("External") { continue }
            if let (Some(id), Some(t), Some(tg)) = (attr(el, "Id"), attr(el, "Type"), attr(el, "Target")) { out.push((id.into(), t.into(), resolve(dir, &unescape(tg)))) }
        }
        out
    }

    fn rel_of(&self, part: &str, kind: &str) -> Option<String> { self.rels(part).into_iter().find(|r| r.1.ends_with(kind)).map(|r| r.2) }

    pub fn len(&self) -> usize { self.slides.len() }
    pub fn is_empty(&self) -> bool { self.slides.is_empty() }

    fn color(&self, el: &str) -> Option<String> {
        if let Some((s, e)) = find_elem(el, 0, "a:srgbClr") { return attr(&el[s..e], "val").map(|v| v.to_uppercase()) }
        if let Some((s, e)) = find_elem(el, 0, "a:schemeClr") { return attr(&el[s..e], "val").and_then(|v| self.colors.get(v)).cloned() }
        if let Some((s, e)) = find_elem(el, 0, "a:sysClr") { return attr(&el[s..e], "lastClr").map(String::from) }
        if let Some((s, e)) = find_elem(el, 0, "a:prstClr") { return attr(&el[s..e], "val").map(|v| match v { "white" => "FFFFFF", "black" => "000000", _ => "808080" }.to_string()) }
        None
    }

    /// The fill of an spPr/bgPr: Some(color), or None (no fill / not solid).
    fn fill(&self, sppr: &str) -> Option<String> {
        if child(sppr, "a:noFill").is_some() { return None }
        child(sppr, "a:solidFill").and_then(|f| self.color(f))
            .or_else(|| child(sppr, "a:gradFill").and_then(|g| find_elem(g, 0, "a:gs").and_then(|(s, e)| self.color(&g[s..e]))))
    }

    /// The slide's background color (slide, then its layout, then master).
    pub fn background(&self, i: usize) -> String {
        let Some(sl) = self.slides.get(i) else { return "FFFFFF".into() };
        let layout = self.rel_of(sl, "/slideLayout");
        let master = layout.as_deref().and_then(|l| self.rel_of(l, "/slideMaster"));
        for p in [Some(sl.clone()), layout, master].into_iter().flatten() {
            let Some(x) = self.text(&p) else { continue };
            let Some((s, e)) = find_elem(&x, 0, "p:bg") else { continue };
            let bg = &x[s..e];
            if let Some(pr) = child(bg, "p:bgPr") { if let Some(c) = self.fill(pr) { return c } }
            if let Some(r) = child(bg, "p:bgRef") { if let Some(c) = self.color(r) { return c } }
        }
        self.colors.get("bg1").cloned().unwrap_or_else(|| "FFFFFF".into())
    }

    fn layer_sp<'a>(&self, tree: &'a str, ph: &(String, Option<String>)) -> Option<&'a str> {
        let all = shapes_in(tree);
        let by_idx = ph.1.as_ref().and_then(|idx| all.iter().find(|sp| ph_of(sp).is_some_and(|p| p.1.as_ref() == Some(idx))));
        by_idx.or_else(|| all.iter().find(|sp| ph_of(sp).is_some_and(|p| p.0 == ph.0)))
            .or_else(|| all.iter().find(|sp| ph_of(sp).is_some_and(|p| same_kind(&p.0, &ph.0))))
            .copied()
    }

    /// Every box on slide `i`, in drawing order.
    pub fn shapes(&self, i: usize) -> Vec<Shape> {
        let Some(sl) = self.slides.get(i) else { return vec![] };
        let Some(x) = self.text(sl) else { return vec![] };
        let layout_p = self.rel_of(sl, "/slideLayout");
        let master_p = layout_p.as_deref().and_then(|l| self.rel_of(l, "/slideMaster"));
        let layout = layout_p.as_deref().and_then(|p| self.text(p)).unwrap_or_default();
        let master = master_p.as_deref().and_then(|p| self.text(p)).unwrap_or_default();
        let srels = self.rels(sl);
        let Some((s, e)) = find_elem(&x, 0, "p:spTree") else { return vec![] };
        let tree = &x[s..e];
        let mut out = Vec::new();
        let ti = inner(tree);
        for (n, (a, b)) in children(ti).into_iter().enumerate() {
            let el = &ti[a..b];
            self.shape(el, Some(n), &layout, &master, &srels, None, &mut out);
        }
        out
    }

    /// A shape (or group) into `out`. `g` maps a group's child coordinates
    /// onto the slide: (off x, y, ext cx, cy, chOff x, y, chExt cx, cy) in EMU.
    #[allow(clippy::too_many_arguments)]
    fn shape(&self, el: &str, idx: Option<usize>, layout: &str, master: &str, rels: &[(String, String, String)], g: Option<[f64; 8]>, out: &mut Vec<Shape>) {
        let tag = tag_name(el);
        let map = |x: f64, y: f64, w: f64, h: f64| -> (f64, f64, f64, f64) {
            let (x, y, w, h) = match g {
                None => (x, y, w, h),
                Some([ox, oy, ex, ey, cx, cy, cex, cey]) => {
                    let sx = if cex > 0.0 { ex / cex } else { 1.0 };
                    let sy = if cey > 0.0 { ey / cey } else { 1.0 };
                    (ox + (x - cx) * sx, oy + (y - cy) * sy, w * sx, h * sy)
                }
            };
            (x / self.cx, y / self.cy, w / self.cx, h / self.cy)
        };
        let xfrm_of = |sppr: Option<&str>| -> Option<(f64, f64, f64, f64)> {
            let xf = sppr.and_then(|p| child(p, "a:xfrm")).or_else(|| child(el, "p:xfrm"))?;
            let off = child(xf, "a:off")?; let ext = child(xf, "a:ext")?;
            Some((num(attr(off, "x")), num(attr(off, "y")), num(attr(ext, "cx")), num(attr(ext, "cy"))))
        };
        match tag {
            "p:grpSp" => {
                let gp = child(el, "p:grpSpPr");
                let Some(xf) = gp.and_then(|p| child(p, "a:xfrm")) else { return };
                let v = |n: &str, a: &str| child(xf, n).map(|c| num(attr(c, a))).unwrap_or(0.0);
                let (ox, oy, ex, ey) = (v("a:off", "x"), v("a:off", "y"), v("a:ext", "cx"), v("a:ext", "cy"));
                // Nested groups: map this group's box through the outer one first.
                let (fx, fy, fw, fh) = map(ox, oy, ex, ey);
                let inner_g = Some([fx * self.cx, fy * self.cy, fw * self.cx, fh * self.cy, v("a:chOff", "x"), v("a:chOff", "y"), v("a:chExt", "cx"), v("a:chExt", "cy")]);
                let i = inner(el);
                for (a, b) in children(i) {
                    let c = &i[a..b];
                    if matches!(tag_name(c), "p:sp" | "p:pic" | "p:grpSp" | "p:graphicFrame" | "p:cxnSp") { self.shape(c, None, layout, master, rels, inner_g, out) }
                }
            }
            "p:sp" | "p:pic" | "p:graphicFrame" | "p:cxnSp" => {
                let sppr = child(el, "p:spPr");
                let ph = ph_of(el);
                let lsp = ph.as_ref().and_then(|p| find_elem(layout, 0, "p:spTree").and_then(|(s, e)| self.layer_sp(&layout[s..e], p)));
                let msp = ph.as_ref().and_then(|p| find_elem(master, 0, "p:spTree").and_then(|(s, e)| self.layer_sp(&master[s..e], p)));
                let geo = xfrm_of(sppr)
                    .or_else(|| lsp.and_then(|s| child(s, "p:spPr")).and_then(|p| child(p, "a:xfrm")).and_then(|xf| Some((num(attr(child(xf, "a:off")?, "x")), num(attr(child(xf, "a:off")?, "y")), num(attr(child(xf, "a:ext")?, "cx")), num(attr(child(xf, "a:ext")?, "cy"))))))
                    .or_else(|| msp.and_then(|s| child(s, "p:spPr")).and_then(|p| child(p, "a:xfrm")).and_then(|xf| Some((num(attr(child(xf, "a:off")?, "x")), num(attr(child(xf, "a:off")?, "y")), num(attr(child(xf, "a:ext")?, "cx")), num(attr(child(xf, "a:ext")?, "cy"))))));
                let Some((x, y, w, h)) = geo else { return };
                let (x, y, w, h) = map(x, y, w, h);
                let body = match tag {
                    "p:pic" => {
                        let emb = find_elem(el, 0, "a:blip").and_then(|(s, e)| attr(&el[s..e], "r:embed").map(String::from));
                        match emb.and_then(|id| rels.iter().find(|r| r.0 == id).map(|r| r.2.clone())) { Some(p) => Body::Picture(p), None => Body::Other("Picture".into()) }
                    }
                    "p:graphicFrame" => {
                        if let Some((s, e)) = find_elem(el, 0, "a:tbl") {
                            let t = &el[s..e];
                            Body::Table(kids(t, "a:tr").iter().map(|tr| kids(tr, "a:tc").iter().map(|tc| {
                                let mut out = Vec::new();
                                let mut at = 0;
                                while let Some((s, e)) = find_elem(tc, at, "a:p") { at = e; out.push(para_text(&tc[s..e])) }
                                out.join(" ")
                            }).collect()).collect())
                        } else if el.contains("/chart\"") || el.contains("drawingml/2006/chart") { Body::Other("Chart".into()) }
                        else if el.contains("diagram") { Body::Other("SmartArt".into()) }
                        else { Body::Other("Object".into()) }
                    }
                    _ => Body::Text,
                };
                let styles = find_elem(master, 0, "p:txStyles").map(|(s, e)| &master[s..e]);
                // Shapes drawn with a theme style (white text on a blue box) take its text color.
                let font = path(el, &["p:style", "a:fontRef"]).and_then(|r| self.color(r));
                let chain = Chain { own: el, layout: lsp, master: msp, styles, ph: ph.as_ref().map(|p| p.0.clone()), font };
                let mut paras = Vec::new();
                let mut anchor = "t".to_string();
                if let Some(tb) = child(el, "p:txBody") {
                    let scale = find_elem(tb, 0, "a:normAutofit").and_then(|(s, e)| attr(&tb[s..e], "fontScale")).map(|v| num(Some(v)) / 100000.0).filter(|v| *v > 0.0).unwrap_or(1.0);
                    anchor = self.body_anchor(&chain).unwrap_or_else(|| if chain.ph.as_deref().is_some_and(|p| p == "ctrTitle" || p == "title") { "ctr".into() } else { "t".into() });
                    for p in kids(tb, "a:p") { paras.push(self.para(p, &chain, scale)) }
                }
                // Fill: own, else the placeholder's on the layout/master, else theme style ref.
                let fill = sppr.and_then(|p| self.fill(p))
                    .or_else(|| if sppr.is_some_and(|p| child(p, "a:noFill").is_some()) { None } else { lsp.and_then(|s| child(s, "p:spPr")).and_then(|p| self.fill(p)) })
                    .or_else(|| if ph.is_none() && sppr.is_none_or(|p| child(p, "a:noFill").is_none()) { path(el, &["p:style", "a:fillRef"]).filter(|r| attr(r, "idx") != Some("0")).and_then(|r| self.color(r)) } else { None });
                let line = sppr.and_then(|p| child(p, "a:ln")).and_then(|l| if child(l, "a:noFill").is_some() { None } else { child(l, "a:solidFill").and_then(|f| self.color(f)) })
                    .or_else(|| if tag == "p:cxnSp" || (ph.is_none() && body == Body::Text && sppr.and_then(|p| child(p, "a:ln")).is_none_or(|l| child(l, "a:noFill").is_none())) { path(el, &["p:style", "a:lnRef"]).filter(|r| attr(r, "idx") != Some("0")).and_then(|r| self.color(r)) } else { None });
                let geom = sppr.and_then(|p| child(p, "a:prstGeom")).and_then(|g| attr(g, "prst")).unwrap_or("rect").to_string();
                out.push(Shape { idx, x, y, w, h, body, paras, fill, line, anchor, geom, ph: ph.map(|p| p.0) });
            }
            _ => {}
        }
    }

    fn body_anchor(&self, c: &Chain) -> Option<String> {
        for l in [Some(c.own), c.layout, c.master].into_iter().flatten() {
            if let Some(a) = path(l, &["p:txBody", "a:bodyPr"]).and_then(|b| attr(b, "anchor")) { return Some(a.to_string()) }
        }
        None
    }

    /// A paragraph's property at its level, looked for in each layer: the
    /// paragraph itself, the box's list styles, layout, master, master text styles.
    fn lvl<T>(&self, c: &Chain, p: &str, level: u32, get: impl Fn(&str) -> Option<T>) -> Option<T> {
        if let Some(v) = child(p, "a:pPr").and_then(&get) { return Some(v) }
        let name = format!("a:lvl{}pPr", level + 1);
        for l in [Some(c.own), c.layout, c.master].into_iter().flatten() {
            if let Some(v) = path(l, &["p:txBody", "a:lstStyle", &name]).and_then(&get) { return Some(v) }
        }
        let st = match c.ph.as_deref() { Some("title" | "ctrTitle") => "p:titleStyle", Some(_) => "p:bodyStyle", None => "p:otherStyle" };
        c.styles.and_then(|s| child(s, st)).and_then(|s| child(s, &name)).and_then(&get)
    }

    fn para(&self, p: &str, c: &Chain, scale: f64) -> Para {
        let level = child(p, "a:pPr").and_then(|pp| attr(pp, "lvl")).and_then(|v| v.parse().ok()).unwrap_or(0);
        let align = self.lvl(c, p, level, |pp| attr(pp, "algn").map(String::from)).unwrap_or_else(|| "l".into());
        let bullet = self.lvl(c, p, level, |pp| {
            if child(pp, "a:buNone").is_some() { Some(None) }
            else if let Some(b) = child(pp, "a:buChar") { Some(Some(attr(b, "char").map(unescape).unwrap_or_else(|| "•".into()))) }
            else if child(pp, "a:buAutoNum").is_some() { Some(Some("•".into())) }
            else { None }
        }).flatten();
        let def_sz = self.lvl(c, p, level, |pp| child(pp, "a:defRPr").and_then(|r| attr(r, "sz")).and_then(|v| v.parse::<f64>().ok())).unwrap_or(1800.0);
        let def_color = c.font.clone().filter(|_| child(p, "a:pPr").and_then(|pp| child(pp, "a:defRPr")).and_then(|r| child(r, "a:solidFill")).is_none())
            .or_else(|| self.lvl(c, p, level, |pp| child(pp, "a:defRPr").and_then(|r| child(r, "a:solidFill")).and_then(|f| self.color(f))));
        let mut size = None;
        let mut runs = Vec::new();
        let i = inner(p);
        for (a, b) in children(i) {
            let el = &i[a..b];
            match tag_name(el) {
                "a:r" | "a:fld" => {
                    let pr = child(el, "a:rPr");
                    if size.is_none() { size = pr.and_then(|r| attr(r, "sz")).and_then(|v| v.parse::<f64>().ok()) }
                    let t = child(el, "a:t").map(|t| unescape(inner(t))).unwrap_or_default();
                    let on = |k: &str| pr.and_then(|r| attr(r, k)).is_some_and(|v| v == "1" || v == "true");
                    let color = pr.and_then(|r| child(r, "a:solidFill")).and_then(|f| self.color(f)).or_else(|| def_color.clone());
                    runs.push(Run { t, b: on("b"), i: on("i"), u: pr.and_then(|r| attr(r, "u")).is_some_and(|v| v != "none"), color });
                }
                "a:br" => runs.push(Run { t: "\n".into(), ..Default::default() }),
                "a:endParaRPr" => if size.is_none() { size = attr(el, "sz").and_then(|v| v.parse::<f64>().ok()) },
                _ => {}
            }
        }
        if runs.iter().all(|r| r.t.trim().is_empty()) { runs.retain(|r| r.t != "\n") }
        let bullet = if runs.iter().all(|r| r.t.trim().is_empty()) { None } else { bullet };
        Para { runs, align, level, bullet, size: size.unwrap_or(def_sz) / 100.0 * scale }
    }

    /// All of a slide's text, top to bottom, for Joy and search.
    pub fn slide_text(&self, i: usize) -> Vec<(usize, String)> {
        self.shapes(i).into_iter().filter(|s| s.body == Body::Text).filter_map(|s| { let t = s.text(); (!t.trim().is_empty()).then(|| (s.idx.unwrap_or(usize::MAX), t)) }).collect()
    }

    /// The title of slide `i` (its title placeholder, else its first text).
    pub fn title(&self, i: usize) -> String {
        let sh = self.shapes(i);
        sh.iter().find(|s| s.ph.as_deref().is_some_and(|p| p == "title" || p == "ctrTitle") && !s.text().trim().is_empty())
            .or_else(|| sh.iter().find(|s| s.body == Body::Text && !s.text().trim().is_empty()))
            .map(|s| s.text().lines().next().unwrap_or("").trim().to_string()).unwrap_or_default()
    }

    /// Changes the text of top-level shape `idx` on slide `i`: one line per
    /// paragraph; a line starting with tabs or "- " is a sub-point. Each
    /// paragraph keeps the look (paragraph and first run properties) of the
    /// one that was in its place.
    pub fn set_text(&mut self, i: usize, idx: usize, text: &str) -> Result<(), String> {
        let sl = self.slides.get(i).cloned().ok_or("No such slide")?;
        let x = self.text(&sl).ok_or("Couldn't read the slide")?;
        let (ts, te) = find_elem(&x, 0, "p:spTree").ok_or("Couldn't read the slide")?;
        let tree = &x[ts..te];
        let open_end = tree.find('>').unwrap() + 1;
        let ti = inner(tree);
        let kids = children(ti);
        let (a, b) = *kids.get(idx).ok_or("No such box on this slide")?;
        let sp = &ti[a..b];
        if tag_name(sp) != "p:sp" { return Err("That box can't be changed on the phone".into()) }
        let (old_paras, body_pr, lst) = match child(sp, "p:txBody") {
            Some(tb) => (kids_owned(tb, "a:p"), child(tb, "a:bodyPr").unwrap_or("<a:bodyPr/>").to_string(), child(tb, "a:lstStyle").unwrap_or("<a:lstStyle/>").to_string()),
            None => (vec![], "<a:bodyPr/>".to_string(), "<a:lstStyle/>".to_string()),
        };
        let mut new = String::new();
        let lines: Vec<&str> = if text.is_empty() { vec![""] } else { text.split('\n').collect() };
        for (n, line) in lines.iter().enumerate() {
            let tabs = line.chars().take_while(|c| *c == '\t').count();
            let rest = &line[tabs..];
            let (sub, rest) = match rest.strip_prefix("- ") { Some(r) => (1, r), None => (0, rest) };
            let level = (tabs + sub).min(8) as u32;
            let model = old_paras.get(n).or(old_paras.last());
            let mut ppr = model.and_then(|p| child(p, "a:pPr")).map(String::from).unwrap_or_default();
            let old_level: u32 = model.and_then(|p| child(p, "a:pPr")).and_then(|pp| attr(pp, "lvl")).and_then(|v| v.parse().ok()).unwrap_or(0);
            if level != old_level || (ppr.is_empty() && level > 0) {
                ppr = if ppr.is_empty() { format!("<a:pPr lvl=\"{level}\"/>") } else { set_attr(&ppr, "lvl", &level.to_string()) };
            }
            let rpr = model.and_then(|p| find_elem(p, 0, "a:rPr").map(|(s, e)| p[s..e].to_string()))
                .or_else(|| model.and_then(|p| find_elem(p, 0, "a:endParaRPr").map(|(s, e)| p[s..e].replacen("<a:endParaRPr", "<a:rPr", 1).replace("</a:endParaRPr>", "</a:rPr>"))))
                .unwrap_or_else(|| "<a:rPr lang=\"en-US\" dirty=\"0\"/>".into());
            let end = model.and_then(|p| find_elem(p, 0, "a:endParaRPr").map(|(s, e)| p[s..e].to_string())).unwrap_or_default();
            if rest.is_empty() { new.push_str(&format!("<a:p>{ppr}{}</a:p>", if end.is_empty() { "<a:endParaRPr lang=\"en-US\" dirty=\"0\"/>".to_string() } else { end })) }
            else { new.push_str(&format!("<a:p>{ppr}<a:r>{rpr}<a:t>{}</a:t></a:r>{end}</a:p>", escape(rest))) }
        }
        let tb = format!("<p:txBody>{body_pr}{lst}{new}</p:txBody>");
        let new_sp = match find_elem(sp, 0, "p:txBody") {
            Some((s, e)) => format!("{}{tb}{}", &sp[..s], &sp[e..]),
            None => { let c = sp.rfind("</p:sp>").unwrap_or(sp.len()); format!("{}{tb}{}", &sp[..c], &sp[c..]) }
        };
        let base = ts + open_end;
        let out = format!("{}{}{}", &x[..base + a], new_sp, &x[base + b..]);
        self.put(&sl, out);
        Ok(())
    }

    fn pres_ids(&self) -> (String, Vec<(usize, usize, String)>) {
        let pres = self.text("ppt/presentation.xml").unwrap_or_default();
        let mut ids = Vec::new();
        if let Some((s, e)) = find_elem(&pres, 0, "p:sldIdLst") {
            let mut at = s;
            while let Some((a, b)) = find_elem(&pres[..e], at, "p:sldId") { ids.push((a, b, pres[a..b].to_string())); at = b }
        }
        (pres, ids)
    }

    fn reload_order(&mut self) {
        let (pres, ids) = self.pres_ids();
        let rels = self.rels("ppt/presentation.xml");
        let _ = pres;
        self.slides = ids.iter().filter_map(|(_, _, el)| attr(el, "r:id").and_then(|r| rels.iter().find(|x| x.0 == r)).map(|x| x.2.clone())).collect();
    }

    /// Moves slide `from` to place `to` (both 0-based).
    pub fn move_slide(&mut self, from: usize, to: usize) -> Result<(), String> {
        let (pres, ids) = self.pres_ids();
        if from >= ids.len() || to >= ids.len() { return Err("No such slide".into()) }
        let mut els: Vec<String> = ids.iter().map(|x| x.2.clone()).collect();
        let el = els.remove(from);
        els.insert(to, el);
        let (s, e) = (ids[0].0, ids.last().unwrap().1);
        self.put("ppt/presentation.xml", format!("{}{}{}", &pres[..s], els.concat(), &pres[e..]));
        self.reload_order();
        Ok(())
    }

    /// Removes slide `i` (and its speaker notes).
    pub fn remove_slide(&mut self, i: usize) -> Result<(), String> {
        if self.slides.len() <= 1 { return Err("A deck needs at least one slide".into()) }
        let sl = self.slides.get(i).cloned().ok_or("No such slide")?;
        let (pres, ids) = self.pres_ids();
        let (a, b, el) = ids.get(i).cloned().ok_or("No such slide")?;
        let rid = attr(&el, "r:id").unwrap_or("").to_string();
        self.put("ppt/presentation.xml", format!("{}{}", &pres[..a], &pres[b..]));
        let pr = self.text("ppt/_rels/presentation.xml.rels").unwrap_or_default();
        if let Some(p) = pr.find(&format!("Id=\"{rid}\"")) {
            let s = pr[..p].rfind("<Relationship").unwrap_or(p);
            let e = pr[p..].find("/>").map(|x| p + x + 2).unwrap_or(p);
            self.put("ppt/_rels/presentation.xml.rels", format!("{}{}", &pr[..s], &pr[e..]));
        }
        let notes = self.rel_of(&sl, "/notesSlide");
        let mut gone = vec![sl.clone(), rels_name(&sl)];
        if let Some(n) = notes { gone.push(rels_name(&n)); gone.push(n) }
        self.parts.retain(|p| !gone.contains(&p.0));
        let ct = self.text("[Content_Types].xml").unwrap_or_default();
        let mut ct2 = ct.clone();
        for g in &gone {
            let pat = format!("PartName=\"/{g}\"");
            if let Some(p) = ct2.find(&pat) {
                let s = ct2[..p].rfind("<Override").unwrap_or(p);
                let e = ct2[p..].find("/>").map(|x| p + x + 2).unwrap_or(p);
                ct2 = format!("{}{}", &ct2[..s], &ct2[e..]);
            }
        }
        if ct2 != ct { self.put("[Content_Types].xml", ct2) }
        self.reload_order();
        Ok(())
    }

    /// The layout a new slide after slide `after` should use: "Title and
    /// Content" style (type obj), else that slide's own layout.
    fn layout_for_new(&self, after: Option<usize>, title_slide: bool) -> Option<String> {
        let master = self.rel_of("ppt/presentation.xml", "/slideMaster")?;
        let layouts: Vec<String> = self.rels(&master).into_iter().filter(|r| r.1.ends_with("/slideLayout")).map(|r| r.2).collect();
        let want = if title_slide { "title" } else { "obj" };
        layouts.iter().find(|l| self.text(l).is_some_and(|x| find_elem(&x, 0, "p:sldLayout").is_some_and(|(s, e)| attr(&x[s..e.min(s + 600)], "type") == Some(want))))
            .cloned()
            .or_else(|| after.and_then(|a| self.slides.get(a)).and_then(|s| self.rel_of(s, "/slideLayout")))
            .or_else(|| layouts.first().cloned())
    }

    /// Adds a slide after slide `after` (None = at the end) with a title and
    /// body text (lines, as in [`Deck::set_text`]). Returns its index.
    pub fn add_slide(&mut self, after: Option<usize>, title: &str, body: &str, title_slide: bool) -> Result<usize, String> {
        let layout = self.layout_for_new(after, title_slide).ok_or("This deck has no slide layouts")?;
        let lx = self.text(&layout).unwrap_or_default();
        // A box for each title/body placeholder of the layout.
        let mut sps = String::new();
        let mut id = 2;
        let (ls, le) = find_elem(&lx, 0, "p:spTree").unwrap_or((0, 0));
        for sp in shapes_in(&lx[ls..le]) {
            let Some((ty, idx)) = ph_of(sp) else { continue };
            let text = match ty.as_str() { "title" | "ctrTitle" => title, "body" | "subTitle" | "obj" => body, _ => continue };
            let idx_attr = idx.map(|i| format!(" idx=\"{i}\"")).unwrap_or_default();
            let ty_attr = if ty == "body" && idx_attr.is_empty() { " type=\"body\"".to_string() } else if ty == "body" || ty == "obj" { String::new() } else { format!(" type=\"{ty}\"") };
            let paras: String = text.split('\n').filter(|l| !l.is_empty() || text.is_empty()).map(|l| {
                let tabs = l.chars().take_while(|c| *c == '\t').count();
                let (sub, rest) = match l[tabs..].strip_prefix("- ") { Some(r) => (1, r), None => (0, &l[tabs..]) };
                let lvl = tabs + sub;
                let ppr = if lvl > 0 { format!("<a:pPr lvl=\"{lvl}\"/>") } else { String::new() };
                if rest.is_empty() { format!("<a:p>{ppr}<a:endParaRPr lang=\"en-US\" dirty=\"0\"/></a:p>") } else { format!("<a:p>{ppr}<a:r><a:rPr lang=\"en-US\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>", escape(rest)) }
            }).collect();
            let paras = if paras.is_empty() { "<a:p><a:endParaRPr lang=\"en-US\" dirty=\"0\"/></a:p>".to_string() } else { paras };
            let name = if ty.contains("itle") && ty != "subTitle" { "Title" } else { "Content" };
            sps.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph{ty_attr}{idx_attr}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>", id - 1));
            id += 1;
        }
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{sps}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>");
        let mut n = 1;
        while self.part(&format!("ppt/slides/slide{n}.xml")).is_some() { n += 1 }
        let name = format!("ppt/slides/slide{n}.xml");
        let rel_target = format!("../slideLayouts/{}", layout.rsplit('/').next().unwrap_or(""));
        self.put(&name, xml);
        self.put(&rels_name(&name), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL_LAYOUT}\" Target=\"{rel_target}\"/></Relationships>"));
        let ct = self.text("[Content_Types].xml").unwrap_or_default();
        self.put("[Content_Types].xml", ct.replacen("</Types>", &format!("<Override PartName=\"/{name}\" ContentType=\"{CT_SLIDE}\"/></Types>"), 1));
        let pr = self.text("ppt/_rels/presentation.xml.rels").unwrap_or_default();
        let mut r = 1;
        while pr.contains(&format!("Id=\"rId{r}\"")) { r += 1 }
        self.put("ppt/_rels/presentation.xml.rels", pr.replacen("</Relationships>", &format!("<Relationship Id=\"rId{r}\" Type=\"{REL_SLIDE}\" Target=\"slides/slide{n}.xml\"/></Relationships>"), 1));
        let (pres, ids) = self.pres_ids();
        let next_id = ids.iter().filter_map(|x| attr(&x.2, "id").and_then(|v| v.parse::<u64>().ok())).max().map(|m| m + 1).unwrap_or(256).max(256);
        let el = format!("<p:sldId id=\"{next_id}\" r:id=\"rId{r}\"/>");
        let at = after.map(|a| a + 1).unwrap_or(ids.len()).min(ids.len());
        let pres = if ids.is_empty() {
            match find_elem(&pres, 0, "p:sldIdLst") {
                Some((s, e)) => format!("{}<p:sldIdLst>{el}</p:sldIdLst>{}", &pres[..s], &pres[e..]),
                None => { let p = find_elem(&pres, 0, "p:sldMasterIdLst").map(|(_, e)| e).unwrap_or(0); format!("{}<p:sldIdLst>{el}</p:sldIdLst>{}", &pres[..p], &pres[p..]) }
            }
        } else if at < ids.len() { format!("{}{el}{}", &pres[..ids[at].0], &pres[ids[at].0..]) } else { let e = ids.last().unwrap().1; format!("{}{el}{}", &pres[..e], &pres[e..]) };
        self.put("ppt/presentation.xml", pres);
        self.reload_order();
        Ok(at)
    }

    /// A deck from an outline: "# Title" starts a slide, other lines (and
    /// "- points") are its body. The first slide is a title slide when it
    /// has no points beyond a subtitle line.
    pub fn from_outline(outline: &str) -> Deck {
        let mut d = Deck::blank();
        let mut slides: Vec<(String, Vec<String>)> = Vec::new();
        for l in outline.lines() {
            let t = l.trim_end();
            if t.trim().is_empty() { continue }
            if let Some(h) = t.trim_start().strip_prefix('#') { slides.push((h.trim_start_matches('#').trim().to_string(), vec![])); continue }
            if slides.is_empty() { slides.push((String::new(), vec![])) }
            let lead = &t[..t.len() - t.trim_start().len()];
            let tabs = lead.matches('\t').count() * 2 + lead.matches(' ').count();
            let body = t.trim_start();
            let body = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")).or_else(|| body.strip_prefix("• ")).unwrap_or(body);
            slides.last_mut().unwrap().1.push(format!("{}{}", "\t".repeat(tabs / 2), body));
        }
        for (n, (title, body)) in slides.iter().enumerate() {
            let first = n == 0 && body.len() <= 1;
            let _ = d.add_slide(None, title, &body.join("\n"), first);
        }
        d
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, String> { write_zip(&self.parts) }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let b = self.to_bytes()?;
        let tmp = path.with_extension("pptx.tmp");
        std::fs::write(&tmp, &b).map_err(|e| format!("Couldn't save: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("Couldn't save: {e}"))
    }

    /// The slide XML (for Undo: put back with [`Deck::restore`]).
    pub fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        self.parts.iter().filter(|p| p.0 == "ppt/presentation.xml" || p.0 == "[Content_Types].xml" || p.0.starts_with("ppt/slides/") || p.0.starts_with("ppt/notesSlides/") || p.0 == "ppt/_rels/presentation.xml.rels").cloned().collect()
    }

    pub fn restore(&mut self, snap: Vec<(String, Vec<u8>)>) {
        self.parts.retain(|p| !(p.0 == "ppt/presentation.xml" || p.0 == "[Content_Types].xml" || p.0.starts_with("ppt/slides/") || p.0.starts_with("ppt/notesSlides/") || p.0 == "ppt/_rels/presentation.xml.rels"));
        self.parts.extend(snap);
        self.reload_order();
    }

    /// An outline of the whole deck, for Joy: slides and their boxes numbered.
    pub fn outline(&self) -> String {
        let mut out = String::new();
        for i in 0..self.len() {
            out.push_str(&format!("Slide {}:\n", i + 1));
            for (idx, t) in self.slide_text(i) {
                let b = if idx == usize::MAX { "-".to_string() } else { format!("{}", idx) };
                out.push_str(&format!("  [box {b}] {}\n", t.replace('\n', "\n          ")));
            }
        }
        out
    }
}

fn kids_owned(el: &str, name: &str) -> Vec<String> { kids(el, name).into_iter().map(String::from).collect() }

fn set_attr(tag: &str, name: &str, val: &str) -> String {
    let open = tag.find('>').unwrap_or(tag.len());
    let pat = format!(" {name}=\"");
    if let Some(p) = tag[..open].find(&pat) {
        let s = p + pat.len();
        let e = tag[s..].find('"').map(|x| s + x).unwrap_or(s);
        format!("{}{val}{}", &tag[..s], &tag[e..])
    } else {
        let at = tag[..open].trim_end_matches('/').len();
        format!("{} {name}=\"{val}\"{}", &tag[..at], &tag[at..])
    }
}

fn para_text(p: &str) -> String {
    let mut s = String::new();
    let mut at = 0;
    while let Some((a, b)) = find_elem(p, at, "a:t") { s.push_str(&unescape(inner(&p[a..b]))); at = b }
    s
}

/// Top-level shapes of a shape tree element.
fn shapes_in(tree: &str) -> Vec<&str> {
    let i = inner(tree);
    children(i).into_iter().map(|(s, e)| &i[s..e]).filter(|c| matches!(tag_name(c), "p:sp" | "p:pic" | "p:graphicFrame")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_outline_decks() {
        let d = Deck::blank();
        assert_eq!(d.len(), 0);
        assert_eq!((d.cx, d.cy), (12192000.0, 6858000.0));
        let d = Deck::from_outline("# Trip to Lisbon\nMarch 2027\n# Plan\n- Flights\n- Hotel\n\t- near the river\n# Budget\n- 1200");
        assert_eq!(d.len(), 3);
        assert_eq!(d.title(0), "Trip to Lisbon");
        assert_eq!(d.title(1), "Plan");
        let s = d.shapes(0);
        let t = s.iter().find(|s| s.ph.as_deref() == Some("ctrTitle")).unwrap();
        assert!(t.w > 0.5 && t.x > 0.0 && t.paras[0].size > 30.0, "title placeholder takes the layout's place and size: {t:?}");
        assert_eq!(t.paras[0].align, "ctr");
        let b = d.shapes(1).into_iter().find(|s| s.ph.as_deref() == Some("body")).unwrap();
        assert_eq!(b.text(), "Flights\nHotel\nnear the river");
        assert_eq!(b.paras[2].level, 1);
        assert_eq!(b.paras[0].bullet.as_deref(), Some("•"));
        assert_eq!(d.background(0), "FFFFFF");
        // A round trip through bytes.
        let d2 = Deck::from_bytes(&d.to_bytes().unwrap()).unwrap();
        assert_eq!(d2.len(), 3);
        assert_eq!(d2.title(2), "Budget");
    }

    #[test]
    fn edit_move_remove_undo() {
        let mut d = Deck::from_outline("# One\n- a\n# Two\n- b\n# Three\n- c");
        let body = d.shapes(1).into_iter().find(|s| s.ph.as_deref() == Some("body")).unwrap();
        d.set_text(1, body.idx.unwrap(), "b & more\n- sub point\nlast").unwrap();
        let b = d.shapes(1).into_iter().find(|s| s.ph.as_deref() == Some("body")).unwrap();
        assert_eq!(b.text(), "b & more\nsub point\nlast");
        assert_eq!(b.paras.iter().map(|p| p.level).collect::<Vec<_>>(), vec![0, 1, 0]);
        let snap = d.snapshot();
        d.move_slide(2, 0).unwrap();
        assert_eq!((0..3).map(|i| d.title(i)).collect::<Vec<_>>(), vec!["Three", "One", "Two"]);
        d.remove_slide(1).unwrap();
        assert_eq!((0..2).map(|i| d.title(i)).collect::<Vec<_>>(), vec!["Three", "Two"]);
        let i = d.add_slide(Some(0), "Middle", "x", false).unwrap();
        assert_eq!(i, 1);
        assert_eq!((0..3).map(|i| d.title(i)).collect::<Vec<_>>(), vec!["Three", "Middle", "Two"]);
        let again = Deck::from_bytes(&d.to_bytes().unwrap()).unwrap();
        assert_eq!((0..3).map(|i| again.title(i)).collect::<Vec<_>>(), vec!["Three", "Middle", "Two"]);
        assert!(!String::from_utf8(again.part("[Content_Types].xml").unwrap().to_vec()).unwrap().contains("slide1.xml\"") || again.slides.contains(&"ppt/slides/slide1.xml".to_string()));
        d.restore(snap);
        assert_eq!((0..3).map(|i| d.title(i)).collect::<Vec<_>>(), vec!["One", "Two", "Three"]);
        assert!(d.remove_slide(9).is_err());
    }

    #[test]
    fn groups_pictures_and_tables() {
        let mut d = Deck::from_outline("# Pics");
        let sl = d.slides[0].clone();
        let x = d.text(&sl).unwrap();
        let extra = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="6096000" y="0"/><a:ext cx="6096000" cy="3429000"/><a:chOff x="0" y="0"/><a:chExt cx="12192000" cy="6858000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="10" name="R"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="ff0000"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="2000" b="1"/><a:t>In a group</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp><p:pic><p:nvPicPr><p:cNvPr id="11" name="P"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="3429000"/><a:ext cx="1219200" cy="685800"/></a:xfrm></p:spPr></p:pic>"#;
        d.put(&sl, x.replacen("</p:spTree>", &format!("{extra}</p:spTree>"), 1));
        let r = d.text(&rels_name(&sl)).unwrap();
        d.put(&rels_name(&sl), r.replacen("</Relationships>", r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#, 1));
        let s = d.shapes(0);
        let g = s.iter().find(|s| s.text() == "In a group").unwrap();
        assert_eq!((g.x, g.y, g.w, g.h), (0.5, 0.0, 0.5, 0.5));
        assert_eq!(g.fill.as_deref(), Some("FF0000"));
        assert!(g.paras[0].runs[0].b && g.paras[0].size == 20.0 && !g.editable());
        let p = s.iter().find(|s| matches!(s.body, Body::Picture(_))).unwrap();
        assert_eq!(p.body, Body::Picture("ppt/media/image1.png".into()));
        assert_eq!((p.x, p.y, p.w), (0.0, 0.5, 0.1));
    }
}

#[cfg(test)]
mod write_sample {
    #[test]
    #[ignore]
    fn write_sample_deck() {
        let mut d = super::Deck::from_outline("# Trip to Lisbon\nMarch 2027\n# Plan\n- Flights\n- Hotel\n\t- near the river\n# Budget\n- 1200");
        d.set_text(1, 2, "Flights & trains\n- Hotel").ok();
        d.move_slide(2, 1).unwrap();
        d.remove_slide(0).unwrap();
        d.save(std::path::Path::new(&std::env::var("PPTX_OUT").unwrap())).unwrap();
    }
}
