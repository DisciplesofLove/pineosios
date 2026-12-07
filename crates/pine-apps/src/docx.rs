//! Word files (.docx) without Word: open one, read and change its
//! paragraphs, save it back.
//!
//! Only the body of `word/document.xml` is rewritten, and only the
//! paragraphs that were changed. Everything else in the file (pictures,
//! headers, footers, comments, fonts, tables) is copied over byte for byte,
//! so a file made in Word or by ATOM keeps its look. Paragraphs holding a
//! picture, an equation or a field, and tables, are shown but not edited
//! here.
//!
//! Markdown and plain text files are opened the same way (as a document
//! made from their lines) and saved back as Markdown or text.
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

/// What a paragraph is, as the phone shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Title, H1, H2, H3, Body, Bullet, Number, Quote }

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Title, Kind::H1, Kind::H2, Kind::H3, Kind::Body, Kind::Bullet, Kind::Number, Kind::Quote];
    pub fn id(self) -> &'static str {
        match self {
            Kind::Title => "title", Kind::H1 => "h1", Kind::H2 => "h2", Kind::H3 => "h3", Kind::Body => "body",
            Kind::Bullet => "bullet", Kind::Number => "number", Kind::Quote => "quote",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Title => "Title", Kind::H1 => "Heading", Kind::H2 => "Subheading", Kind::H3 => "Small heading", Kind::Body => "Text",
            Kind::Bullet => "Bullets", Kind::Number => "Numbers", Kind::Quote => "Quote",
        }
    }
    pub fn from_id(s: &str) -> Option<Kind> { Kind::ALL.into_iter().find(|k| k.id() == s.trim().to_lowercase()) }
    /// The Word style name (as in styles.xml `w:name`) for this kind.
    fn style_name(self) -> Option<&'static str> {
        match self {
            Kind::Title => Some("title"), Kind::H1 => Some("heading 1"), Kind::H2 => Some("heading 2"), Kind::H3 => Some("heading 3"),
            Kind::Quote => Some("quote"), Kind::Bullet | Kind::Number => Some("list paragraph"), Kind::Body => None,
        }
    }
    fn md_prefix(self) -> &'static str {
        match self {
            Kind::Title | Kind::H1 => "# ", Kind::H2 => "## ", Kind::H3 => "### ", Kind::Bullet => "- ", Kind::Number => "1. ",
            Kind::Quote => "> ", Kind::Body => "",
        }
    }
}

/// A piece of a paragraph's text with its look.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span { pub text: String, pub bold: bool, pub italic: bool, pub underline: bool }

/// One block of the body as the phone shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Para { kind: Kind, spans: Vec<Span>, locked: Option<&'static str> },
    Table { rows: Vec<Vec<String>> },
    Other,
}

impl Shown {
    pub fn text(&self) -> String {
        match self {
            Shown::Para { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
            Shown::Table { rows } => rows.iter().map(|r| r.join(" | ")).collect::<Vec<_>>().join("\n"),
            Shown::Other => String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format { Docx, Markdown, Text }

impl Format {
    pub fn of(path: &Path) -> Option<Format> {
        match path.extension()?.to_str()?.to_lowercase().as_str() {
            "docx" => Some(Format::Docx), "md" | "markdown" => Some(Format::Markdown), "txt" => Some(Format::Text), _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Doc {
    /// Every part of the zip, in order; changed ones are replaced on save.
    parts: Vec<(String, Vec<u8>)>,
    main: String,
    /// document.xml up to and including `<w:body>`.
    head: String,
    /// Body elements, as XML.
    pub blocks: Vec<String>,
    /// `<w:sectPr>` and the closing tags.
    tail: String,
    styles: BTreeMap<String, String>,
    nums: BTreeMap<String, bool>,
    pub format: Format,
}

// ------------------------------------------------------------------ XML bits

fn is_name_end(c: u8) -> bool { matches!(c, b' ' | b'>' | b'/' | b'\t' | b'\n' | b'\r') }

/// Where the element starting at `start` (a `<`) ends (one past its `>`).
pub(crate) fn elem_end(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut i = start;
    while i < b.len() {
        if b[i] != b'<' { i += 1; continue }
        if s[i..].starts_with("<!--") { i = s[i..].find("-->").map(|e| i + e + 3).unwrap_or(b.len()); continue }
        if s[i..].starts_with("<?") || s[i..].starts_with("<!") { i = s[i..].find('>').map(|e| i + e + 1).unwrap_or(b.len()); continue }
        let close = b.get(i + 1) == Some(&b'/');
        let Some(e) = s[i..].find('>').map(|e| i + e) else { return b.len() };
        let selfc = b[e - 1] == b'/';
        if close { depth -= 1 } else if !selfc { depth += 1 }
        i = e + 1;
        if depth <= 0 { return i }
    }
    b.len()
}

/// The next element called `name` at or after `from` (any depth): (start, end).
pub(crate) fn find_elem(s: &str, from: usize, name: &str) -> Option<(usize, usize)> {
    let pat = format!("<{name}");
    let mut at = from;
    while let Some(p) = s[at..].find(&pat) {
        let st = at + p;
        let after = st + pat.len();
        if s.as_bytes().get(after).is_some_and(|&c| is_name_end(c)) { return Some((st, elem_end(s, st))) }
        at = after;
    }
    None
}

/// The top-level elements of `s`: (start, end) pairs.
pub(crate) fn children(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = s[i..].find('<') {
        let st = i + p;
        if s[st..].starts_with("</") { break }
        let e = elem_end(s, st);
        if e <= st { break }
        out.push((st, e));
        i = e;
    }
    out
}

pub(crate) fn tag_name(el: &str) -> &str {
    let b = el.as_bytes();
    let mut e = 1;
    while e < b.len() && !is_name_end(b[e]) { e += 1 }
    &el[1..e]
}

/// The inside of an element (between its open and close tags).
pub(crate) fn inner(el: &str) -> &str {
    let Some(o) = el.find('>') else { return "" };
    if el.as_bytes()[o - 1] == b'/' { return "" }
    let c = el.rfind("</").unwrap_or(el.len());
    if c > o { &el[o + 1..c] } else { "" }
}

pub(crate) fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let open = &tag[..tag.find('>').unwrap_or(tag.len())];
    let pat = format!(" {name}=\"");
    let p = open.find(&pat)? + pat.len();
    let e = open[p..].find('"')? + p;
    Some(&open[p..e])
}

pub fn unescape(s: &str) -> String {
    if !s.contains('&') { return s.to_string() }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(e) = rest.find(';') else { break };
        let ent = &rest[1..e];
        let c = match ent {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c { Some(c) => { out.push(c); rest = &rest[e + 1..] } None => { out.push('&'); rest = &rest[1..] } }
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\t').fold(String::with_capacity(s.len()), |mut o, c| {
        match c { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), c => o.push(c) }
        o
    })
}

/// A on/off property in rPr (`<w:b/>`, `<w:b w:val="0"/>`).
fn flag(rpr: &str, name: &str) -> bool {
    match find_elem(rpr, 0, name) {
        Some((s, e)) => !matches!(attr(&rpr[s..e], "w:val"), Some("0" | "false" | "off" | "none")),
        None => false,
    }
}

fn remove_elems(s: &str, names: &[&str]) -> String {
    let mut s = s.to_string();
    for n in names {
        while let Some((a, b)) = find_elem(&s, 0, n) { s.replace_range(a..b, "") }
    }
    s
}

// ------------------------------------------------------------- paragraphs

struct ParaInfo { ppr: String, style: Option<String>, num: Option<String>, spans: Vec<Span>, base_rpr: String, locked: Option<&'static str> }

fn para_info(p: &str) -> ParaInfo {
    let body = inner(p);
    let (ppr, rest_from) = match children(body).first() {
        Some(&(s, e)) if tag_name(&body[s..e]) == "w:pPr" => (body[s..e].to_string(), e),
        _ => (String::new(), 0),
    };
    let style = find_elem(&ppr, 0, "w:pStyle").and_then(|(s, e)| attr(&ppr[s..e], "w:val")).map(String::from);
    let num = find_elem(&ppr, 0, "w:numId").and_then(|(s, e)| attr(&ppr[s..e], "w:val")).filter(|v| *v != "0").map(String::from);
    let locked = if ["<w:drawing", "<w:pict", "<w:object"].iter().any(|t| body.contains(t)) { Some("picture") }
        else if body.contains("<m:oMath") { Some("equation") }
        else if body.contains("<w:fldChar") || body.contains("<w:fldSimple") { Some("field") }
        else { None };
    let mut spans: Vec<Span> = Vec::new();
    let mut base_rpr = String::new();
    let mut at = rest_from;
    let rest = body;
    while let Some((s, e)) = find_elem(rest, at, "w:r") {
        let r = &rest[s..e];
        at = e;
        let rin = inner(r);
        let rpr = match children(rin).first() { Some(&(a, b)) if tag_name(&rin[a..b]) == "w:rPr" => rin[a..b].to_string(), _ => String::new() };
        if spans.is_empty() && base_rpr.is_empty() { base_rpr = rpr.clone() }
        let (bold, italic) = (flag(&rpr, "w:b"), flag(&rpr, "w:i"));
        let underline = flag(&rpr, "w:u");
        let mut text = String::new();
        for (a, b) in children(rin) {
            let el = &rin[a..b];
            match tag_name(el) {
                "w:t" => text.push_str(&unescape(inner(el))),
                "w:tab" | "w:ptab" => text.push('\t'),
                "w:br" | "w:cr" => text.push(' '),
                "w:noBreakHyphen" => text.push('-'),
                "w:sym" => text.push('•'),
                _ => {}
            }
        }
        if text.is_empty() { continue }
        match spans.last_mut() {
            Some(l) if l.bold == bold && l.italic == italic && l.underline == underline => l.text.push_str(&text),
            _ => spans.push(Span { text, bold, italic, underline }),
        }
    }
    ParaInfo { ppr, style, num, spans, base_rpr, locked }
}

fn table_rows(t: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut at = 0;
    while let Some((s, e)) = find_elem(t, at, "w:tr") {
        let tr = &t[s..e];
        at = e;
        let mut cells = Vec::new();
        let mut c_at = 0;
        while let Some((cs, ce)) = find_elem(tr, c_at, "w:tc") {
            let tc = &tr[cs..ce];
            c_at = ce;
            let mut paras = Vec::new();
            let mut p_at = 0;
            while let Some((ps, pe)) = find_elem(tc, p_at, "w:p") {
                p_at = pe;
                paras.push(para_info(&tc[ps..pe]).spans.iter().map(|s| s.text.clone()).collect::<String>());
            }
            cells.push(paras.join("\n").trim().to_string());
        }
        rows.push(cells);
    }
    rows
}

/// `**bold**`, `*italic*` and `__underline__` marks, as typed in the editor.
pub fn marked(spans: &[Span]) -> String {
    let mut out = String::new();
    for s in spans {
        let t = s.text.replace('\\', "\\\\").replace('*', "\\*").replace("__", "\\_\\_");
        let (lead, core, trail) = split_ws(&t);
        out.push_str(lead);
        if core.is_empty() { continue }
        if s.underline { out.push_str("__") }
        if s.bold { out.push_str("**") }
        if s.italic { out.push('*') }
        out.push_str(core);
        if s.italic { out.push('*') }
        if s.bold { out.push_str("**") }
        if s.underline { out.push_str("__") }
        out.push_str(trail);
    }
    out
}

fn split_ws(t: &str) -> (&str, &str, &str) {
    let core = t.trim();
    if core.is_empty() { return (t, "", "") }
    let a = t.find(core).unwrap_or(0);
    (&t[..a], core, &t[a + core.len()..])
}

/// The spans in text typed with `**`, `*` and `__` marks.
pub fn unmark(s: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut b, mut i, mut u) = (false, false, false);
    let mut cur = String::new();
    let push = |out: &mut Vec<Span>, cur: &mut String, b, i, u| {
        if cur.is_empty() { return }
        match out.last_mut() {
            Some(l) if l.bold == b && l.italic == i && l.underline == u => l.text.push_str(cur),
            _ => out.push(Span { text: cur.clone(), bold: b, italic: i, underline: u }),
        }
        cur.clear();
    };
    let ch: Vec<char> = s.chars().collect();
    let mut k = 0;
    while k < ch.len() {
        let c = ch[k];
        if c == '\\' && k + 1 < ch.len() { cur.push(ch[k + 1]); k += 2; continue }
        if c == '*' && ch.get(k + 1) == Some(&'*') { push(&mut out, &mut cur, b, i, u); b = !b; k += 2; continue }
        if c == '*' { push(&mut out, &mut cur, b, i, u); i = !i; k += 1; continue }
        if c == '_' && ch.get(k + 1) == Some(&'_') { push(&mut out, &mut cur, b, i, u); u = !u; k += 2; continue }
        cur.push(c);
        k += 1;
    }
    push(&mut out, &mut cur, b, i, u);
    out
}

fn run_xml(base: &str, s: &Span) -> String {
    // rPr children must keep the schema's order: b and i come right after
    // rStyle/rFonts, u comes later (after the size), so u goes last.
    let base = remove_elems(base, &["w:b", "w:bCs", "w:i", "w:iCs", "w:u"]);
    let inside = inner(&base).to_string();
    let mut early = String::new();
    if s.bold { early.push_str("<w:b/><w:bCs/>") }
    if s.italic { early.push_str("<w:i/><w:iCs/>") }
    let mut props = inside.clone();
    let cut = ["w:rFonts", "w:rStyle"].iter().find_map(|n| find_elem(&props, 0, n).map(|(_, e)| e)).unwrap_or(0);
    props.insert_str(cut, &early);
    // u belongs after sz/szCs/highlight; before effects/lang etc. Put it
    // before the first of those that follow it, else at the end.
    if s.underline {
        let after_u = ["w:effect", "w:bdr", "w:shd", "w:fitText", "w:vertAlign", "w:rtl", "w:cs", "w:em", "w:lang", "w:eastAsianLayout", "w:specVanish", "w:oMath"];
        let at = after_u.iter().filter_map(|n| find_elem(&props, 0, n).map(|(s, _)| s)).min().unwrap_or(props.len());
        props.insert_str(at, "<w:u w:val=\"single\"/>");
    }
    let rpr = if props.is_empty() { String::new() } else { format!("<w:rPr>{props}</w:rPr>") };
    let mut t = String::new();
    for (n, part) in s.text.split('\t').enumerate() {
        if n > 0 { t.push_str("<w:tab/>") }
        if !part.is_empty() { t.push_str(&format!("<w:t xml:space=\"preserve\">{}</w:t>", escape(part))) }
    }
    format!("<w:r>{rpr}{t}</w:r>")
}

// --------------------------------------------------------------- templates

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const CT_STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const CT_NUMBERING: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";
const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_NUMBERING: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";

fn style_def(id: &str, name: &str) -> String {
    let (ppr, rpr) = match name {
        "title" => ("<w:spacing w:after=\"120\"/>", "<w:sz w:val=\"52\"/><w:szCs w:val=\"52\"/>"),
        "heading 1" => ("<w:keepNext/><w:spacing w:before=\"360\" w:after=\"120\"/><w:outlineLvl w:val=\"0\"/>", "<w:b/><w:bCs/><w:color w:val=\"2F5496\"/><w:sz w:val=\"36\"/><w:szCs w:val=\"36\"/>"),
        "heading 2" => ("<w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/><w:outlineLvl w:val=\"1\"/>", "<w:b/><w:bCs/><w:color w:val=\"2F5496\"/><w:sz w:val=\"28\"/><w:szCs w:val=\"28\"/>"),
        "heading 3" => ("<w:keepNext/><w:spacing w:before=\"200\" w:after=\"60\"/><w:outlineLvl w:val=\"2\"/>", "<w:b/><w:bCs/><w:sz w:val=\"24\"/><w:szCs w:val=\"24\"/>"),
        "quote" => ("<w:ind w:left=\"720\" w:right=\"720\"/>", "<w:i/><w:iCs/><w:color w:val=\"595959\"/>"),
        "list paragraph" => ("<w:ind w:left=\"720\"/><w:contextualSpacing/>", ""),
        _ => ("", ""),
    };
    let nice: String = name.split(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect::<Vec<_>>().join(" ");
    let display = if name.starts_with("heading") || name == "title" || name == "quote" || name == "list paragraph" { name.to_string() } else { nice };
    format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{display}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>")
}

fn styles_xml() -> String {
    format!(concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#, "\n",
        r#"<w:styles {}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault>"#,
        r#"<w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>"#,
        r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
        r#"<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>"#,
        "{}</w:styles>"),
        NS, [("Title", "title"), ("Heading1", "heading 1"), ("Heading2", "heading 2"), ("Heading3", "heading 3"), ("Quote", "quote"), ("ListParagraph", "list paragraph")]
            .iter().map(|(i, n)| style_def(i, n)).collect::<String>())
}

fn abstract_num(id: u32, bullet: bool) -> String {
    let lvls: String = (0..9).map(|l| {
        let ind = 720 * (l + 1);
        if bullet {
            let sym = ["•", "◦", "▪"][l as usize % 3];
            format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"{sym}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{ind}\" w:hanging=\"360\"/></w:pPr></w:lvl>")
        } else {
            let fmt = ["decimal", "lowerLetter", "lowerRoman"][l as usize % 3];
            format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"%{}.\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{ind}\" w:hanging=\"360\"/></w:pPr></w:lvl>", l + 1)
        }
    }).collect();
    format!("<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{lvls}</w:abstractNum>")
}

fn blank_parts(body: &str) -> Vec<(String, Vec<u8>)> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {NS}><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    vec![
        ("[Content_Types].xml".into(), ct.as_bytes().to_vec()),
        ("_rels/.rels".into(), rels.as_bytes().to_vec()),
        ("word/document.xml".into(), doc.into_bytes()),
        ("word/_rels/document.xml.rels".into(), doc_rels.as_bytes().to_vec()),
        ("word/styles.xml".into(), styles_xml().into_bytes()),
    ]
}

/// A Markdown-ish line: (kind, text with marks).
pub fn md_line(line: &str) -> (Kind, String) {
    let t = line.trim_end();
    let l = t.trim_start();
    for (p, k) in [("### ", Kind::H3), ("## ", Kind::H2), ("# ", Kind::H1), ("> ", Kind::Quote), ("- ", Kind::Bullet), ("* ", Kind::Bullet), ("• ", Kind::Bullet)] {
        if let Some(r) = l.strip_prefix(p) { return (k, r.trim().to_string()) }
    }
    if let Some((n, r)) = l.split_once(". ") {
        if !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()) { return (Kind::Number, r.trim().to_string()) }
    }
    (Kind::Body, t.to_string())
}

/// Paragraphs from Markdown-ish text: one per non-empty line.
pub fn md_paras(text: &str) -> Vec<(Kind, String)> {
    text.lines().filter(|l| !l.trim().is_empty()).map(md_line).collect()
}

/// A zip from parts, in order ([Content_Types].xml first, as Office writes it).
pub(crate) fn write_zip(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut order: Vec<&(String, Vec<u8>)> = parts.iter().collect();
    order.sort_by_key(|(n, _)| n != "[Content_Types].xml");
    for (name, bytes) in order {
        z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        z.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

// ---------------------------------------------------------------------- Doc

pub(crate) fn read_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "This isn't a Word file PineOS can read (it may be an old .doc or damaged).".to_string())?;
    let mut parts = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| format!("Couldn't read the file: {e}"))?;
        if f.is_dir() { continue }
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|e| format!("Couldn't read the file: {e}"))?;
        parts.push((f.name().to_string(), b));
    }
    Ok(parts)
}

impl Doc {
    /// A new, empty Word document.
    pub fn blank() -> Doc { Doc::from_parts(blank_parts(""), Format::Docx).expect("template") }

    /// A Word document from Markdown-ish text.
    pub fn from_markdown(text: &str, format: Format) -> Doc {
        let mut d = Doc::blank();
        d.format = format;
        for (k, t) in md_paras(text) { let n = d.blocks.len(); d.insert(n, k, &t); }
        d
    }

    pub fn open(path: &Path) -> Result<Doc, String> {
        let format = Format::of(path).ok_or("Writer opens .docx, .md and .txt files.")?;
        let bytes = std::fs::read(path).map_err(|e| format!("Couldn't open {}: {e}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))?;
        match format {
            Format::Docx => Doc::from_parts(read_zip(&bytes)?, Format::Docx),
            f => Ok(Doc::from_markdown(&String::from_utf8_lossy(&bytes), f)),
        }
    }

    fn part(&self, name: &str) -> Option<&[u8]> { self.parts.iter().find(|(n, _)| n == name).map(|(_, b)| b.as_slice()) }
    fn part_str(&self, name: &str) -> Option<String> { self.part(name).map(|b| String::from_utf8_lossy(b).into_owned()) }
    fn set_part(&mut self, name: &str, b: Vec<u8>) {
        match self.parts.iter_mut().find(|(n, _)| n == name) { Some(p) => p.1 = b, None => self.parts.push((name.to_string(), b)) }
    }

    fn from_parts(parts: Vec<(String, Vec<u8>)>, format: Format) -> Result<Doc, String> {
        let mut d = Doc { parts, main: String::new(), head: String::new(), blocks: Vec::new(), tail: String::new(), styles: BTreeMap::new(), nums: BTreeMap::new(), format };
        let rels = d.part_str("_rels/.rels").unwrap_or_default();
        let mut main = "word/document.xml".to_string();
        let mut at = 0;
        while let Some((s, e)) = find_elem(&rels, at, "Relationship") {
            at = e;
            let r = &rels[s..e];
            if attr(r, "Type").is_some_and(|t| t.ends_with("/officeDocument")) {
                if let Some(t) = attr(r, "Target") { main = t.trim_start_matches('/').to_string() }
            }
        }
        let xml = d.part_str(&main).ok_or("This file has no document inside.")?;
        let bs = find_elem(&xml, 0, "w:body").ok_or("This file has no document body.")?.0;
        let open_end = bs + xml[bs..].find('>').ok_or("Broken document")? + 1;
        let close = xml.rfind("</w:body>").ok_or("Broken document")?;
        let body = &xml[open_end..close];
        let kids = children(body);
        let mut tail_from = body.len();
        for &(s, e) in &kids {
            if tag_name(&body[s..e]) == "w:sectPr" { tail_from = s; break }
            d.blocks.push(body[s..e].to_string());
        }
        d.head = xml[..open_end].to_string();
        d.tail = format!("{}{}", &body[tail_from..], &xml[close..]);
        d.main = main;
        d.read_styles();
        Ok(d)
    }

    fn dir(&self) -> &str { self.main.rsplit_once('/').map(|(d, _)| d).unwrap_or("") }
    fn sib(&self, name: &str) -> String { if self.dir().is_empty() { name.into() } else { format!("{}/{name}", self.dir()) } }
    fn rels_name(&self) -> String {
        let file = self.main.rsplit('/').next().unwrap_or("document.xml");
        self.sib(&format!("_rels/{file}.rels"))
    }

    /// The target of the main part's relationship of `kind`, if any.
    fn rel_target(&self, kind: &str) -> Option<String> {
        let rels = self.part_str(&self.rels_name())?;
        let mut at = 0;
        while let Some((s, e)) = find_elem(&rels, at, "Relationship") {
            at = e;
            let r = &rels[s..e];
            if attr(r, "Type") == Some(kind) {
                let t = attr(r, "Target")?;
                return Some(if let Some(abs) = t.strip_prefix('/') { abs.to_string() } else { self.sib(t) });
            }
        }
        None
    }

    /// Makes sure the main part has a `kind` relationship; returns the part's name.
    fn ensure_part(&mut self, kind: &str, file: &str, ct: &str, xml: impl FnOnce() -> String) -> String {
        if let Some(t) = self.rel_target(kind) {
            if self.part(&t).is_none() { let x = xml(); self.set_part(&t, x.into_bytes()) }
            return t;
        }
        let name = self.sib(file);
        let x = xml();
        self.set_part(&name, x.into_bytes());
        let rn = self.rels_name();
        let mut rels = self.part_str(&rn).unwrap_or_else(|| r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.into());
        let mut n = 1;
        while rels.contains(&format!("Id=\"rIdPine{n}\"")) { n += 1 }
        if let Some(p) = rels.rfind("</Relationships>") {
            rels.insert_str(p, &format!("<Relationship Id=\"rIdPine{n}\" Type=\"{kind}\" Target=\"{file}\"/>"));
        }
        self.set_part(&rn, rels.into_bytes());
        let mut ct_xml = self.part_str("[Content_Types].xml").unwrap_or_default();
        let pn = format!("/{name}");
        if !ct_xml.contains(&format!("PartName=\"{pn}\"")) {
            if let Some(p) = ct_xml.rfind("</Types>") { ct_xml.insert_str(p, &format!("<Override PartName=\"{pn}\" ContentType=\"{ct}\"/>")) }
            self.set_part("[Content_Types].xml", ct_xml.into_bytes());
        }
        name
    }

    fn read_styles(&mut self) {
        self.styles.clear();
        self.nums.clear();
        if let Some(sx) = self.rel_target(REL_STYLES).and_then(|t| self.part_str(&t)) {
            let mut at = 0;
            while let Some((s, e)) = find_elem(&sx, at, "w:style") {
                at = e;
                let st = &sx[s..e];
                if attr(st, "w:type").is_some_and(|t| t != "paragraph") { continue }
                let (Some(id), Some(name)) = (attr(st, "w:styleId"), find_elem(st, 0, "w:name").and_then(|(a, b)| attr(&st[a..b], "w:val"))) else { continue };
                self.styles.insert(id.to_string(), name.to_lowercase());
            }
        }
        if let Some(nx) = self.rel_target(REL_NUMBERING).and_then(|t| self.part_str(&t)) {
            let mut abs: BTreeMap<String, bool> = BTreeMap::new();
            let mut at = 0;
            while let Some((s, e)) = find_elem(&nx, at, "w:abstractNum") {
                at = e;
                let a = &nx[s..e];
                let bullet = find_elem(a, 0, "w:numFmt").and_then(|(x, y)| attr(&a[x..y], "w:val")) == Some("bullet");
                if let Some(id) = attr(a, "w:abstractNumId") { abs.insert(id.to_string(), bullet); }
            }
            let mut at = 0;
            while let Some((s, e)) = find_elem(&nx, at, "w:num") {
                at = e;
                let n = &nx[s..e];
                let a = find_elem(n, 0, "w:abstractNumId").and_then(|(x, y)| attr(&n[x..y], "w:val")).unwrap_or("");
                if let Some(id) = attr(n, "w:numId") { self.nums.insert(id.to_string(), abs.get(a).copied().unwrap_or(false)); }
            }
        }
    }

    fn kind_of(&self, style: Option<&str>, num: Option<&str>) -> Kind {
        let name = style.map(|s| self.styles.get(s).cloned().unwrap_or_else(|| s.to_lowercase())).unwrap_or_default();
        let n = name.replace(' ', "");
        if let Some(num) = num { return if self.nums.get(num).copied().unwrap_or(n.contains("bullet")) { Kind::Bullet } else { Kind::Number } }
        match n.as_str() {
            "title" => Kind::Title,
            "heading1" => Kind::H1,
            "heading2" | "subtitle" => Kind::H2,
            _ if n.starts_with("heading") => Kind::H3,
            "quote" | "intensequote" => Kind::Quote,
            _ if n.starts_with("listbullet") => Kind::Bullet,
            _ if n.starts_with("listnumber") => Kind::Number,
            _ => Kind::Body,
        }
    }

    pub fn shown(&self, i: usize) -> Shown {
        let Some(b) = self.blocks.get(i) else { return Shown::Other };
        match tag_name(b) {
            "w:p" => {
                let p = para_info(b);
                Shown::Para { kind: self.kind_of(p.style.as_deref(), p.num.as_deref()), spans: p.spans, locked: p.locked }
            }
            "w:tbl" => Shown::Table { rows: table_rows(b) },
            _ => {
                // A content control or the like: show its paragraphs' text, locked.
                let mut spans = Vec::new();
                let mut at = 0;
                while let Some((s, e)) = find_elem(b, at, "w:p") { at = e; let mut sp = para_info(&b[s..e]).spans; if !spans.is_empty() && !sp.is_empty() { sp[0].text.insert(0, ' ') } spans.extend(sp) }
                if spans.is_empty() { Shown::Other } else { Shown::Para { kind: Kind::Body, spans, locked: Some("box") } }
            }
        }
    }

    pub fn editable(&self, i: usize) -> bool { matches!(self.shown(i), Shown::Para { locked: None, .. }) }

    /// A style id for `kind`, adding the style to the file if it has none.
    fn style_id(&mut self, kind: Kind) -> Option<String> {
        let want = kind.style_name()?;
        if let Some((id, _)) = self.styles.iter().find(|(_, n)| n.as_str() == want) { return Some(id.clone()) }
        let base: String = want.split(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect();
        let mut id = base.clone();
        let mut n = 2;
        while self.styles.contains_key(&id) { id = format!("{base}{n}"); n += 1 }
        let target = self.ensure_part(REL_STYLES, "styles.xml", CT_STYLES, styles_xml);
        let mut sx = self.part_str(&target).unwrap_or_default();
        // The template already has it (a fresh styles.xml was just made).
        if let Some(found) = { self.styles.clear(); self.read_styles(); self.styles.iter().find(|(_, n)| n.as_str() == want).map(|(i, _)| i.clone()) } { return Some(found) }
        if let Some(p) = sx.rfind("</w:styles>") { sx.insert_str(p, &style_def(&id, want)) }
        self.set_part(&target, sx.into_bytes());
        self.read_styles();
        Some(id)
    }

    /// A numId for bullets or numbers: one the file already uses, else a new list.
    fn num_id(&mut self, bullet: bool) -> String {
        for b in &self.blocks {
            if tag_name(b) != "w:p" { continue }
            if let Some(n) = para_info(b).num { if self.nums.get(&n) == Some(&bullet) { return n } }
        }
        if let Some((n, _)) = self.nums.iter().find(|(_, &v)| v == bullet) { return n.clone() }
        let empty = || format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering {NS}></w:numbering>"#);
        let target = self.ensure_part(REL_NUMBERING, "numbering.xml", CT_NUMBERING, empty);
        let mut nx = self.part_str(&target).unwrap_or_default();
        let mut max_abs = 0u32;
        let mut at = 0;
        while let Some((s, e)) = find_elem(&nx, at, "w:abstractNum") { at = e; if let Some(v) = attr(&nx[s..e], "w:abstractNumId").and_then(|v| v.parse::<u32>().ok()) { max_abs = max_abs.max(v + 1) } }
        let max_num = self.nums.keys().filter_map(|k| k.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        // abstractNums must all come before the nums.
        let first_num = find_elem(&nx, 0, "w:num").map(|(s, _)| s).or_else(|| nx.rfind("</w:numbering>")).unwrap_or(nx.len());
        nx.insert_str(first_num, &abstract_num(max_abs, bullet));
        if let Some(p) = nx.rfind("</w:numbering>") { nx.insert_str(p, &format!("<w:num w:numId=\"{max_num}\"><w:abstractNumId w:val=\"{max_abs}\"/></w:num>")) }
        self.set_part(&target, nx.into_bytes());
        self.read_styles();
        max_num.to_string()
    }

    /// A paragraph's XML with `kind` and text, keeping the old one's
    /// spacing, alignment and font where there is an old one.
    fn para_xml(&mut self, old: Option<&str>, kind: Kind, marked_text: &str) -> String {
        let (mut ppr, base_rpr, old_kind) = match old {
            Some(o) => { let p = para_info(o); let k = self.kind_of(p.style.as_deref(), p.num.as_deref()); (p.ppr, p.base_rpr, Some(k)) }
            None => (String::new(), String::new(), None),
        };
        if old_kind != Some(kind) {
            ppr = remove_elems(&ppr, &["w:pStyle", "w:numPr", "w:outlineLvl"]);
            let mut inside = inner(&ppr).to_string();
            let mut lead = String::new();
            if let Some(id) = self.style_id(kind) { lead.push_str(&format!("<w:pStyle w:val=\"{}\"/>", escape(&id))) }
            if matches!(kind, Kind::Bullet | Kind::Number) {
                let n = self.num_id(kind == Kind::Bullet);
                lead.push_str(&format!("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{n}\"/></w:numPr>"));
            }
            // pStyle is first; numPr comes after keepNext/keepLines/pageBreakBefore/framePr/widowControl.
            let keep = ["w:keepNext", "w:keepLines", "w:pageBreakBefore", "w:framePr", "w:widowControl"];
            let cut = keep.iter().filter_map(|n| find_elem(&inside, 0, n).map(|(_, e)| e)).max().unwrap_or(0);
            let (style_part, num_part) = match lead.find("<w:numPr>") { Some(p) => (lead[..p].to_string(), lead[p..].to_string()), None => (lead.clone(), String::new()) };
            inside.insert_str(cut, &num_part);
            inside.insert_str(0, &style_part);
            ppr = if inside.is_empty() { String::new() } else { format!("<w:pPr>{inside}</w:pPr>") };
        }
        // The paragraph mark's own run look (pPr/rPr) is kept as it was.
        let runs: String = unmark(marked_text).iter().map(|s| run_xml(&base_rpr, s)).collect();
        format!("<w:p>{ppr}{runs}</w:p>")
    }

    /// Changes paragraph `i`. Several lines make several paragraphs.
    pub fn set(&mut self, i: usize, kind: Kind, text: &str) -> Result<usize, String> {
        if !self.editable(i) { return Err("That part can't be changed on the phone yet. Ask Joy, or edit it on the PC.".into()) }
        let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() { self.blocks.remove(i); return Ok(0) }
        let old = self.blocks[i].clone();
        let mut new = Vec::new();
        for l in &lines { new.push(self.para_xml(Some(&old), kind, l)) }
        let n = new.len();
        self.blocks.splice(i..=i, new);
        Ok(n)
    }

    /// Adds a paragraph at `at` (it moves the one there down).
    pub fn insert(&mut self, at: usize, kind: Kind, text: &str) {
        let at = at.min(self.blocks.len());
        // Keep the look of the paragraph above for plain text.
        let near = (0..at).rev().find(|&j| self.editable(j)).map(|j| self.blocks[j].clone());
        let p = match &near { Some(n) if kind == Kind::Body && matches!(self.shown_kind(n), Kind::Body) => self.para_xml(Some(n), kind, text), _ => self.para_xml(None, kind, text) };
        self.blocks.insert(at, p);
    }

    fn shown_kind(&self, xml: &str) -> Kind { let p = para_info(xml); self.kind_of(p.style.as_deref(), p.num.as_deref()) }

    pub fn remove(&mut self, i: usize) -> bool { if i < self.blocks.len() { self.blocks.remove(i); true } else { false } }

    pub fn len(&self) -> usize { self.blocks.len() }
    pub fn is_empty(&self) -> bool { self.blocks.is_empty() }

    /// The document as Markdown (for Joy and for .md files).
    pub fn markdown(&self, numbered: bool) -> String {
        let mut out = String::new();
        for i in 0..self.blocks.len() {
            let line = match self.shown(i) {
                Shown::Para { kind, spans, locked } => {
                    let t = marked(&spans);
                    match locked { Some(what) if numbered => format!("{}{t} ({what}, can't be changed here)", kind.md_prefix()), _ => format!("{}{t}", kind.md_prefix()) }
                }
                Shown::Table { rows } => rows.iter().map(|r| format!("| {} |", r.join(" | "))).collect::<Vec<_>>().join("\n"),
                Shown::Other => continue,
            };
            if numbered { out.push_str(&format!("[{}] ", i + 1)) }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    pub fn plain(&self) -> String { (0..self.blocks.len()).map(|i| self.shown(i).text()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n") }

    pub fn words(&self) -> usize { (0..self.blocks.len()).map(|i| self.shown(i).text().split_whitespace().count()).sum() }

    /// The whole file as bytes, in its own format.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        match self.format {
            Format::Markdown => return Ok(self.markdown(false).into_bytes()),
            Format::Text => return Ok(self.plain().into_bytes()),
            Format::Docx => {}
        }
        let doc = format!("{}{}{}", self.head, self.blocks.concat(), self.tail);
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        // [Content_Types].xml goes first, as Word writes it.
        let mut order: Vec<&(String, Vec<u8>)> = self.parts.iter().collect();
        order.sort_by_key(|(n, _)| n != "[Content_Types].xml");
        for (name, bytes) in order {
            z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
            let b = if *name == self.main { doc.as_bytes() } else { bytes.as_slice() };
            z.write_all(b).map_err(|e| e.to_string())?;
        }
        Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
    }

    /// Writes the file (to a temporary name first, so a crash can't leave half a file).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let b = self.to_bytes()?;
        if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = path.with_file_name(format!(".{}.saving", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        std::fs::write(&tmp, b).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Couldn't save: {e}"))
    }

    /// Switches to Word format (for "Save as Word").
    pub fn as_docx(&mut self) { self.format = Format::Docx }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word_like() -> Vec<u8> {
        // A file shaped like Word's: its own styles, a picture paragraph, a table, a numbered list.
        let mut parts = blank_parts(concat!(
            r#"<w:p w14:paraId="1"><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Report</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Georgia"/><w:sz w:val="24"/></w:rPr><w:t xml:space="preserve">Sales were </w:t></w:r><w:r><w:rPr><w:rFonts w:ascii="Georgia"/><w:b/><w:sz w:val="24"/></w:rPr><w:t>up &amp; away</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:drawing><wp:inline/></w:drawing></w:r><w:r><w:t>Figure 1</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Q1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>10</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>First</w:t></w:r></w:p>"#,
        ));
        parts.push(("word/media/image1.png".into(), vec![1, 2, 3, 4]));
        let numbering = format!(r#"<w:numbering {NS}><w:abstractNum w:abstractNumId="3"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="3"/></w:num></w:numbering>"#);
        parts.push(("word/numbering.xml".into(), numbering.into_bytes()));
        let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>"#;
        parts.iter_mut().find(|p| p.0 == "word/_rels/document.xml.rels").unwrap().1 = rels.as_bytes().to_vec();
        Doc::from_parts(parts, Format::Docx).unwrap().to_bytes().unwrap()
    }

    fn reopen(d: &Doc) -> Doc { Doc::from_parts(read_zip(&d.to_bytes().unwrap()).unwrap(), Format::Docx).unwrap() }

    #[test]
    fn reads_word_files() {
        let d = Doc::from_parts(read_zip(&word_like()).unwrap(), Format::Docx).unwrap();
        assert_eq!(d.len(), 5);
        assert!(matches!(d.shown(0), Shown::Para { kind: Kind::H1, .. }));
        match d.shown(1) {
            Shown::Para { kind: Kind::Body, spans, locked: None } => {
                assert_eq!(spans.len(), 3);
                assert_eq!(spans[1], Span { text: "up & away".into(), bold: true, italic: false, underline: false });
            }
            s => panic!("{s:?}"),
        }
        assert!(matches!(d.shown(2), Shown::Para { locked: Some("picture"), .. }));
        assert_eq!(d.shown(3), Shown::Table { rows: vec![vec!["Q1".into(), "10".into()]] });
        assert!(matches!(d.shown(4), Shown::Para { kind: Kind::Number, .. }));
        assert_eq!(marked(&match d.shown(1) { Shown::Para { spans, .. } => spans, _ => unreachable!() }), "Sales were **up & away**.");
    }

    #[test]
    fn edits_keep_the_rest_of_the_file() {
        let orig = word_like();
        let mut d = Doc::from_parts(read_zip(&orig).unwrap(), Format::Docx).unwrap();
        let untouched = d.blocks[0].clone();
        d.set(1, Kind::Body, "Sales were **way up** and *rising*").unwrap();
        assert!(d.set(2, Kind::Body, "x").is_err(), "picture paragraphs are locked");
        let d2 = reopen(&d);
        assert_eq!(d2.blocks[0], untouched, "unchanged paragraphs are byte for byte the same");
        assert!(d2.blocks[1].contains("<w:jc w:val=\"both\"/>"), "alignment kept");
        assert!(d2.blocks[1].contains("Georgia"), "font kept");
        assert!(d2.blocks[2].contains("<w:drawing>"));
        match d2.shown(1) {
            Shown::Para { spans, .. } => {
                assert_eq!(spans.iter().map(|s| (s.text.as_str(), s.bold, s.italic)).collect::<Vec<_>>(),
                    vec![("Sales were ", false, false), ("way up", true, false), (" and ", false, false), ("rising", false, true)]);
            }
            s => panic!("{s:?}"),
        }
        let z = read_zip(&d.to_bytes().unwrap()).unwrap();
        assert_eq!(z.iter().find(|p| p.0 == "word/media/image1.png").unwrap().1, vec![1, 2, 3, 4], "pictures copied");
        assert_eq!(z[0].0, "[Content_Types].xml");
    }

    #[test]
    fn styles_and_lists() {
        let mut d = Doc::from_parts(read_zip(&word_like()).unwrap(), Format::Docx).unwrap();
        d.insert(5, Kind::Number, "Second");
        d.insert(6, Kind::Bullet, "A dot");
        d.insert(0, Kind::Title, "Big title");
        let d = reopen(&d);
        assert!(matches!(d.shown(0), Shown::Para { kind: Kind::Title, .. }), "title style added to the file");
        assert!(d.blocks[6].contains("w:numId w:val=\"7\""), "numbers continue the file's own list");
        assert!(matches!(d.shown(7), Shown::Para { kind: Kind::Bullet, .. }), "a bullet list was added: {}", d.blocks[7]);
        let nx = d.part_str("word/numbering.xml").unwrap();
        assert!(nx.find("<w:abstractNum ").unwrap() < nx.find("<w:num ").unwrap() && nx.rfind("<w:abstractNum ").unwrap() < nx.find("<w:num ").unwrap(), "abstractNums before nums");
    }

    #[test]
    fn blank_and_markdown() {
        let mut d = Doc::from_markdown("# Letter\nDear Sam,\n- one\n- two\n1. first\n> wise words", Format::Docx);
        assert_eq!(d.len(), 6);
        let kinds: Vec<Kind> = (0..6).map(|i| match d.shown(i) { Shown::Para { kind, .. } => kind, _ => Kind::Body }).collect();
        assert_eq!(kinds, vec![Kind::H1, Kind::Body, Kind::Bullet, Kind::Bullet, Kind::Number, Kind::Quote]);
        let d2 = reopen(&d);
        assert_eq!(d2.markdown(false), "# Letter\nDear Sam,\n- one\n- two\n1. first\n> wise words\n");
        assert_eq!(d.set(1, Kind::Body, "Dear Sam,\nThanks!").unwrap(), 2);
        assert_eq!(d.len(), 7);
        d.format = Format::Markdown;
        assert!(String::from_utf8(d.to_bytes().unwrap()).unwrap().contains("Thanks!"));
    }

    #[test]
    fn marks_round_trip() {
        for s in ["plain", "**b** and *i* and __u__", "a \\* star", "  lead **x**"] {
            assert_eq!(marked(&unmark(s)).trim(), s.trim(), "{s}");
        }
        assert_eq!(escape("a<b&\"c"), "a&lt;b&amp;&quot;c");
        assert_eq!(unescape("&#x41;&#66;&amp;&lt;"), "AB&<");
    }
}
