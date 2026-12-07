//! Excel files (.xlsx) and CSV without Excel: open one, read and change
//! cells, save it back.
//!
//! Like Writer's .docx code, only what changed is rewritten: the cells you
//! edit (and formulas that depend on them) get new XML, every other cell,
//! row, style, chart, picture and sheet is kept byte for byte. Formulas are
//! worked out here for the common functions (SUM, AVERAGE, IF...); ones this
//! can't work out keep the value Excel saved, and the file asks Excel to
//! recalculate everything when it next opens.
use crate::docx::{attr, children, escape, find_elem, inner, read_zip, tag_name, unescape, write_zip};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Val { Empty, Num(f64), Text(String), Bool(bool), Err(String) }

impl Val {
    fn num(&self) -> Option<f64> {
        match self {
            Val::Num(n) => Some(*n), Val::Bool(b) => Some(if *b { 1.0 } else { 0.0 }), Val::Empty => Some(0.0),
            Val::Text(t) => t.trim().parse().ok(), Val::Err(_) => None,
        }
    }
    fn text(&self) -> String {
        match self {
            Val::Num(n) => fmt_num(*n), Val::Text(t) => t.clone(), Val::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
            Val::Empty => String::new(), Val::Err(e) => e.clone(),
        }
    }
    fn truthy(&self) -> bool { match self { Val::Bool(b) => *b, Val::Text(t) => t.eq_ignore_ascii_case("true"), v => v.num().is_some_and(|n| n != 0.0) } }
}

pub fn fmt_num(n: f64) -> String {
    if n.is_nan() || n.is_infinite() { return "#NUM!".into() }
    if n == n.trunc() && n.abs() < 1e15 { return format!("{}", n as i64) }
    let s = format!("{:.10}", n);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

#[derive(Debug, Clone)]
pub struct Cell {
    /// The cell's XML as it was in the file, while it hasn't changed.
    raw: Option<String>,
    style: Option<String>,
    pub value: Val,
    pub formula: Option<String>,
    /// Part of a shared or array formula: shown, not edited here.
    pub locked: bool,
}

#[derive(Debug, Clone, Default)]
struct Row { open: String, cells: BTreeMap<u32, Cell> }

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    part: String,
    head: String,
    tail: String,
    rows: BTreeMap<u32, Row>,
    changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format { Xlsx, Csv, Tsv }

impl Format {
    pub fn of(path: &Path) -> Option<Format> {
        match path.extension()?.to_str()?.to_lowercase().as_str() {
            "xlsx" | "xlsm" => Some(Format::Xlsx), "csv" => Some(Format::Csv), "tsv" => Some(Format::Tsv), _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Book {
    parts: Vec<(String, Vec<u8>)>,
    wb_part: String,
    pub sheets: Vec<Sheet>,
    dates: HashSet<u32>,
    /// Custom date looks, as chrono format strings, by style.
    dfmt: BTreeMap<u32, String>,
    pcts: HashSet<u32>,
    /// Number looks by style: (decimals, thousands commas, currency sign).
    nfmt: BTreeMap<u32, (Option<usize>, bool, String)>,
    pub format: Format,
}

// ------------------------------------------------------------- cell names

pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 { let r = (c - 1) % 26; s.push(b'A' + r as u8); c = (c - 1) / 26; }
    s.reverse();
    String::from_utf8(s).unwrap()
}

/// "B3" -> (col 1, row 3). Rows count from 1, columns from 0. `$` is allowed.
pub fn parse_ref(r: &str) -> Option<(u32, u32)> {
    let r = r.trim().replace('$', "").to_uppercase();
    let split = r.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = r.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_uppercase()) { return None }
    let row: u32 = digits.parse().ok().filter(|&n| n >= 1 && n <= 1_048_576)?;
    let col = letters.bytes().fold(0u32, |a, b| a * 26 + (b - b'A' + 1) as u32) - 1;
    (col < 16384).then_some((col, row))
}

pub fn cell_name(col: u32, row: u32) -> String { format!("{}{row}", col_name(col)) }

// --------------------------------------------------------------- formulas

#[derive(Debug, Clone, PartialEq)]
enum Tok { Num(f64), Str(String), Ref(u32, u32), Range((u32, u32), (u32, u32)), Func(String), Op(String), LP, RP, Comma, Bool(bool) }

fn lex(f: &str) -> Result<Vec<Tok>, String> {
    let ch: Vec<char> = f.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if c.is_whitespace() { i += 1; continue }
        if c == '"' {
            let mut s = String::new();
            i += 1;
            while i < ch.len() { if ch[i] == '"' { if ch.get(i + 1) == Some(&'"') { s.push('"'); i += 2; continue } break } s.push(ch[i]); i += 1 }
            i += 1;
            out.push(Tok::Str(s));
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && ch.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < ch.len() && (ch[i].is_ascii_digit() || ch[i] == '.') { i += 1 }
            if i < ch.len() && (ch[i] == 'e' || ch[i] == 'E') && ch.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                i += 2;
                while i < ch.len() && ch[i].is_ascii_digit() { i += 1 }
            }
            let s: String = ch[st..i].iter().collect();
            out.push(Tok::Num(s.parse().map_err(|_| "bad number")?));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '$' || c == '_' {
            let st = i;
            while i < ch.len() && (ch[i].is_ascii_alphanumeric() || ch[i] == '$' || ch[i] == '_' || ch[i] == '.') { i += 1 }
            let w: String = ch[st..i].iter().collect();
            if ch.get(i) == Some(&'!') { return Err("other sheets".into()) }
            if ch.get(i) == Some(&'(') { out.push(Tok::Func(w.to_uppercase())); continue }
            if let Some(a) = parse_ref(&w) {
                if ch.get(i) == Some(&':') {
                    let st2 = i + 1;
                    let mut j = st2;
                    while j < ch.len() && (ch[j].is_ascii_alphanumeric() || ch[j] == '$') { j += 1 }
                    let w2: String = ch[st2..j].iter().collect();
                    let b = parse_ref(&w2).ok_or("bad range")?;
                    out.push(Tok::Range(a, b));
                    i = j;
                } else { out.push(Tok::Ref(a.0, a.1)) }
                continue;
            }
            match w.to_uppercase().as_str() { "TRUE" => out.push(Tok::Bool(true)), "FALSE" => out.push(Tok::Bool(false)), _ => return Err(format!("unknown name {w}")) }
            continue;
        }
        let two: String = ch[i..(i + 2).min(ch.len())].iter().collect();
        if ["<=", ">=", "<>"].contains(&two.as_str()) { out.push(Tok::Op(two)); i += 2; continue }
        match c {
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '<' | '>' | '%' => out.push(Tok::Op(c.to_string())),
            '(' => out.push(Tok::LP), ')' => out.push(Tok::RP), ',' | ';' => out.push(Tok::Comma),
            _ => return Err(format!("can't read '{c}'")),
        }
        i += 1;
    }
    Ok(out)
}

/// A value or a list of values (from a range).
#[derive(Debug, Clone)]
enum Ev { One(Val), Many(Vec<Val>) }

impl Ev {
    fn one(self) -> Val { match self { Ev::One(v) => v, Ev::Many(v) => v.into_iter().next().unwrap_or(Val::Empty) } }
    fn all(self) -> Vec<Val> { match self { Ev::One(v) => vec![v], Ev::Many(v) => v } }
}

struct Parser<'a> { t: Vec<Tok>, i: usize, get: &'a dyn Fn(u32, u32) -> Val, depth: u32 }

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> { self.t.get(self.i) }
    fn next(&mut self) -> Option<Tok> { let t = self.t.get(self.i).cloned(); self.i += 1; t }
    fn op(&self, ops: &[&str]) -> Option<String> { match self.peek() { Some(Tok::Op(o)) if ops.contains(&o.as_str()) => Some(o.clone()), _ => None } }

    fn expr(&mut self) -> Result<Ev, String> {
        self.depth += 1;
        if self.depth > 200 { return Err("too deep".into()) }
        let mut a = self.concat()?;
        while let Some(o) = self.op(&["=", "<>", "<", ">", "<=", ">="]) {
            self.i += 1;
            let b = self.concat()?.one();
            let a1 = a.one();
            let ord = match (a1.num().filter(|_| !matches!(a1, Val::Text(_))), b.num().filter(|_| !matches!(b, Val::Text(_)))) {
                (Some(x), Some(y)) => x.partial_cmp(&y),
                _ => Some(a1.text().to_lowercase().cmp(&b.text().to_lowercase())),
            }.ok_or("bad compare")?;
            use std::cmp::Ordering::*;
            let r = match o.as_str() { "=" => ord == Equal, "<>" => ord != Equal, "<" => ord == Less, ">" => ord == Greater, "<=" => ord != Greater, _ => ord != Less };
            a = Ev::One(Val::Bool(r));
        }
        self.depth -= 1;
        Ok(a)
    }
    fn concat(&mut self) -> Result<Ev, String> {
        let mut a = self.add()?;
        while self.op(&["&"]).is_some() { self.i += 1; let b = self.add()?.one(); a = Ev::One(Val::Text(a.one().text() + &b.text())) }
        Ok(a)
    }
    fn arith(a: Val, b: Val, o: &str) -> Result<Val, String> {
        if let Val::Err(e) = &a { return Ok(Val::Err(e.clone())) }
        if let Val::Err(e) = &b { return Ok(Val::Err(e.clone())) }
        let (x, y) = (a.num().ok_or("#VALUE!")?, b.num().ok_or("#VALUE!")?);
        Ok(match o {
            "+" => Val::Num(x + y), "-" => Val::Num(x - y), "*" => Val::Num(x * y),
            "/" => if y == 0.0 { Val::Err("#DIV/0!".into()) } else { Val::Num(x / y) },
            _ => Val::Num(x.powf(y)),
        })
    }
    fn add(&mut self) -> Result<Ev, String> {
        let mut a = self.mul()?;
        while let Some(o) = self.op(&["+", "-"]) { self.i += 1; let b = self.mul()?.one(); a = Ev::One(Self::arith(a.one(), b, &o)?) }
        Ok(a)
    }
    fn mul(&mut self) -> Result<Ev, String> {
        let mut a = self.pow()?;
        while let Some(o) = self.op(&["*", "/"]) { self.i += 1; let b = self.pow()?.one(); a = Ev::One(Self::arith(a.one(), b, &o)?) }
        Ok(a)
    }
    fn pow(&mut self) -> Result<Ev, String> {
        let mut a = self.unary()?;
        while self.op(&["^"]).is_some() { self.i += 1; let b = self.unary()?.one(); a = Ev::One(Self::arith(a.one(), b, "^")?) }
        Ok(a)
    }
    fn unary(&mut self) -> Result<Ev, String> {
        if let Some(o) = self.op(&["-", "+"]) {
            self.i += 1;
            let v = self.unary()?.one();
            return Ok(Ev::One(if o == "-" { Self::arith(Val::Num(0.0), v, "-")? } else { v }));
        }
        let mut v = self.atom()?;
        while self.op(&["%"]).is_some() { self.i += 1; v = Ev::One(Self::arith(v.one(), Val::Num(100.0), "/")?) }
        Ok(v)
    }
    fn atom(&mut self) -> Result<Ev, String> {
        match self.next().ok_or("formula ends early")? {
            Tok::Num(n) => Ok(Ev::One(Val::Num(n))),
            Tok::Str(s) => Ok(Ev::One(Val::Text(s))),
            Tok::Bool(b) => Ok(Ev::One(Val::Bool(b))),
            Tok::Ref(c, r) => Ok(Ev::One((self.get)(c, r))),
            Tok::Range(a, b) => {
                let (c0, c1, r0, r1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
                if (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64 > 200_000 { return Err("range too big".into()) }
                let mut v = Vec::new();
                for r in r0..=r1 { for c in c0..=c1 { v.push((self.get)(c, r)) } }
                Ok(Ev::Many(v))
            }
            Tok::LP => { let v = self.expr()?; if self.next() != Some(Tok::RP) { return Err("missing )".into()) } Ok(v) }
            Tok::Func(name) => {
                if self.next() != Some(Tok::LP) { return Err("missing (".into()) }
                let mut args = Vec::new();
                if self.peek() != Some(&Tok::RP) {
                    loop {
                        args.push(self.expr()?);
                        match self.next() { Some(Tok::Comma) => continue, Some(Tok::RP) => break, _ => return Err("missing )".into()) }
                    }
                } else { self.i += 1 }
                func(&name, args).map(Ev::One)
            }
            t => Err(format!("unexpected {t:?}")),
        }
    }
}

fn nums(args: Vec<Ev>) -> Vec<f64> {
    // Like Excel: in ranges only numbers count; typed-in values count when they're numbers.
    let mut out = Vec::new();
    for a in args {
        match a {
            Ev::Many(v) => out.extend(v.iter().filter_map(|x| if let Val::Num(n) = x { Some(*n) } else { None })),
            Ev::One(v) => if let Some(n) = v.num().filter(|_| !matches!(v, Val::Empty)) { out.push(n) },
        }
    }
    out
}

fn func(name: &str, args: Vec<Ev>) -> Result<Val, String> {
    let n = args.len();
    let first_err = args.iter().flat_map(|a| match a { Ev::One(v) => vec![v.clone()], Ev::Many(v) => v.clone() }).find(|v| matches!(v, Val::Err(_)));
    if let Some(e) = first_err.filter(|_| !matches!(name, "IFERROR" | "ISERROR" | "COUNT" | "COUNTA")) { return Ok(e) }
    let num1 = |args: Vec<Ev>, i: usize| -> Result<f64, String> { args.into_iter().nth(i).map(Ev::one).and_then(|v| v.num()).ok_or_else(|| "#VALUE!".to_string()) };
    Ok(match name {
        "SUM" => Val::Num(nums(args).iter().sum()),
        "AVERAGE" => { let v = nums(args); if v.is_empty() { Val::Err("#DIV/0!".into()) } else { Val::Num(v.iter().sum::<f64>() / v.len() as f64) } }
        "MIN" => Val::Num(nums(args).into_iter().fold(f64::INFINITY, f64::min)).pipe_zero(),
        "MAX" => Val::Num(nums(args).into_iter().fold(f64::NEG_INFINITY, f64::max)).pipe_zero(),
        "COUNT" => Val::Num(args.into_iter().flat_map(Ev::all).filter(|v| matches!(v, Val::Num(_))).count() as f64),
        "COUNTA" => Val::Num(args.into_iter().flat_map(Ev::all).filter(|v| !matches!(v, Val::Empty)).count() as f64),
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
            let digits = if n > 1 { num1(args.clone(), 1)? } else { 0.0 };
            let x = num1(args, 0)?;
            let m = 10f64.powi(digits as i32);
            let y = x * m;
            Val::Num(match name { "ROUND" => y.abs().round().copysign(y), "ROUNDUP" => y.abs().ceil().copysign(y), _ => y.abs().floor().copysign(y) } / m)
        }
        "ABS" => Val::Num(num1(args, 0)?.abs()),
        "SQRT" => { let x = num1(args, 0)?; if x < 0.0 { Val::Err("#NUM!".into()) } else { Val::Num(x.sqrt()) } }
        "INT" => Val::Num(num1(args, 0)?.floor()),
        "MOD" => { let (a, b) = (num1(args.clone(), 0)?, num1(args, 1)?); if b == 0.0 { Val::Err("#DIV/0!".into()) } else { Val::Num(a - b * (a / b).floor()) } }
        "PRODUCT" => Val::Num(nums(args).iter().product()),
        "IF" => {
            let mut it = args.into_iter();
            let c = it.next().ok_or("IF needs a test")?.one();
            let yes = it.next().map(Ev::one).unwrap_or(Val::Bool(true));
            let no = it.next().map(Ev::one).unwrap_or(Val::Bool(false));
            if c.truthy() { yes } else { no }
        }
        "IFERROR" => { let mut it = args.into_iter(); let v = it.next().ok_or("IFERROR needs a value")?.one(); if matches!(v, Val::Err(_)) { it.next().map(Ev::one).unwrap_or(Val::Empty) } else { v } }
        "AND" => Val::Bool(args.into_iter().flat_map(Ev::all).all(|v| v.truthy())),
        "OR" => Val::Bool(args.into_iter().flat_map(Ev::all).any(|v| v.truthy())),
        "NOT" => Val::Bool(!args.into_iter().next().ok_or("NOT needs a value")?.one().truthy()),
        "CONCAT" | "CONCATENATE" => Val::Text(args.into_iter().flat_map(Ev::all).map(|v| v.text()).collect()),
        "LEN" => Val::Num(args.into_iter().next().ok_or("LEN needs text")?.one().text().chars().count() as f64),
        "UPPER" => Val::Text(args.into_iter().next().ok_or("UPPER needs text")?.one().text().to_uppercase()),
        "LOWER" => Val::Text(args.into_iter().next().ok_or("LOWER needs text")?.one().text().to_lowercase()),
        "TRIM" => Val::Text(args.into_iter().next().ok_or("TRIM needs text")?.one().text().split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => return Err(format!("{name} isn't worked out on the phone")),
    })
}

trait PipeZero { fn pipe_zero(self) -> Val; }
impl PipeZero for Val { fn pipe_zero(self) -> Val { match self { Val::Num(n) if n.is_infinite() => Val::Num(0.0), v => v } } }

/// Works out a formula (without its leading `=`). Err = can't be done here.
pub fn eval(f: &str, get: &dyn Fn(u32, u32) -> Val) -> Result<Val, String> {
    let mut p = Parser { t: lex(f)?, i: 0, get, depth: 0 };
    let v = p.expr()?.one();
    if p.i < p.t.len() { return Err("extra text after the formula".into()) }
    Ok(v)
}

/// The cells a formula reads.
fn refs(f: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for t in lex(f).unwrap_or_default() {
        match t {
            Tok::Ref(c, r) => out.push((c, r)),
            Tok::Range(a, b) => for r in a.1.min(b.1)..=a.1.max(b.1).min(a.1.min(b.1) + 5000) { for c in a.0.min(b.0)..=a.0.max(b.0) { out.push((c, r)) } },
            _ => {}
        }
    }
    out
}

/// What someone typed into a cell: a formula, number, TRUE/FALSE, or text.
pub fn typed(s: &str) -> (Option<String>, Val) {
    let t = s.trim();
    if t.is_empty() { return (None, Val::Empty) }
    if let Some(f) = t.strip_prefix('=').filter(|f| !f.trim().is_empty()) { return (Some(f.trim().to_string()), Val::Empty) }
    if t.eq_ignore_ascii_case("true") { return (None, Val::Bool(true)) }
    if t.eq_ignore_ascii_case("false") { return (None, Val::Bool(false)) }
    let clean: String = t.chars().filter(|c| !matches!(c, ',' | '$' | ' ')).collect();
    if let Some(p) = clean.strip_suffix('%').and_then(|p| p.parse::<f64>().ok()) { return (None, Val::Num(p / 100.0)) }
    if let Ok(n) = clean.parse::<f64>() { if clean.chars().any(|c| c.is_ascii_digit()) && !clean.contains("inf") && !clean.contains("nan") { return (None, Val::Num(n)) } }
    (None, Val::Text(s.trim_end().to_string()))
}

// ------------------------------------------------------------ templates

const SS_NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn blank_parts() -> Vec<(String, Vec<u8>)> {
    let p = |n: &str, s: String| (n.to_string(), s.into_bytes());
    vec![
        p("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into()),
        p("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        p("xl/workbook.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook {SS_NS}><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>"#)),
        p("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        p("xl/worksheets/sheet1.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet {SS_NS}><sheetData/></worksheet>"#)),
        p("xl/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet {}><fonts count="2"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><b/><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#, r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#)),
    ]
}

// ------------------------------------------------------------------ CSV

pub fn csv_rows(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut it = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        if q {
            if c == '"' { if it.peek() == Some(&'"') { cur.push('"'); it.next(); } else { q = false } } else { cur.push(c) }
            continue;
        }
        match c {
            '"' if cur.is_empty() => q = true,
            c if c == sep => row.push(std::mem::take(&mut cur)),
            '\r' => {}
            '\n' => { row.push(std::mem::take(&mut cur)); rows.push(std::mem::take(&mut row)); }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || !row.is_empty() { row.push(cur); rows.push(row); }
    rows
}

fn csv_field(s: &str, sep: char) -> String {
    if s.contains(sep) || s.contains('"') || s.contains('\n') || s.contains('\r') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

// ---------------------------------------------------------------- Book

fn parse_cell(xml: &str, shared: &[String]) -> Option<(u32, u32, Cell)> {
    let (col, row) = parse_ref(attr(xml, "r")?)?;
    let t = attr(xml, "t").unwrap_or("n");
    let body = inner(xml);
    let v = find_elem(body, 0, "v").map(|(a, b)| unescape(inner(&body[a..b])));
    let f_el = find_elem(body, 0, "f").map(|(a, b)| &body[a..b]);
    let formula = f_el.map(|f| unescape(inner(f))).filter(|f| !f.is_empty());
    let locked = f_el.is_some_and(|f| attr(f, "t").is_some_and(|t| t == "shared" || t == "array" || t == "dataTable"));
    let value = match t {
        "s" => v.and_then(|i| i.trim().parse::<usize>().ok()).and_then(|i| shared.get(i).cloned()).map(Val::Text).unwrap_or(Val::Empty),
        "inlineStr" => Val::Text(find_elem(body, 0, "is").map(|(a, b)| text_of(&body[a..b])).unwrap_or_default()),
        "str" => Val::Text(v.unwrap_or_default()),
        "b" => Val::Bool(v.as_deref() == Some("1")),
        "e" => Val::Err(v.unwrap_or_else(|| "#ERROR".into())),
        _ => v.and_then(|v| v.trim().parse().ok()).map(Val::Num).unwrap_or(Val::Empty),
    };
    Some((col, row, Cell { raw: Some(xml.to_string()), style: attr(xml, "s").map(String::from), value, formula, locked }))
}

/// The text of an `<si>` / `<is>`: every `<t>`, skipping phonetic guides.
fn text_of(el: &str) -> String {
    let mut out = String::new();
    for (a, b) in children(inner(el)) {
        let c = &inner(el)[a..b];
        match tag_name(c) {
            "t" => out.push_str(&unescape(inner(c))),
            "r" => if let Some((x, y)) = find_elem(c, 0, "t") { out.push_str(&unescape(inner(&c[x..y]))) },
            _ => {}
        }
    }
    out
}

impl Cell {
    fn xml(&self, col: u32, row: u32) -> String {
        if let Some(r) = &self.raw { return r.clone() }
        let s = self.style.as_ref().map(|s| format!(" s=\"{s}\"")).unwrap_or_default();
        let r = cell_name(col, row);
        let f = self.formula.as_ref().map(|f| format!("<f>{}</f>", escape(f))).unwrap_or_default();
        match &self.value {
            Val::Empty if f.is_empty() => format!("<c r=\"{r}\"{s}/>"),
            Val::Empty => format!("<c r=\"{r}\"{s}>{f}</c>"),
            Val::Num(n) => format!("<c r=\"{r}\"{s}>{f}<v>{}</v></c>", if n.is_finite() { format!("{n}") } else { "0".into() }),
            Val::Bool(b) => format!("<c r=\"{r}\"{s} t=\"b\">{f}<v>{}</v></c>", *b as u8),
            Val::Err(e) => format!("<c r=\"{r}\"{s} t=\"e\">{f}<v>{}</v></c>", escape(e)),
            Val::Text(t) if self.formula.is_some() => format!("<c r=\"{r}\"{s} t=\"str\">{f}<v>{}</v></c>", escape(t)),
            Val::Text(t) => format!("<c r=\"{r}\"{s} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escape(t)),
        }
    }
}

impl Sheet {
    fn blank(name: &str) -> Sheet {
        Sheet { name: name.into(), part: String::new(), head: format!("<worksheet {SS_NS}><sheetData>"), tail: "</sheetData></worksheet>".into(), rows: BTreeMap::new(), changed: true }
    }

    pub fn get(&self, col: u32, row: u32) -> Option<&Cell> { self.rows.get(&row)?.cells.get(&col) }

    pub fn value(&self, col: u32, row: u32) -> Val { self.get(col, row).map(|c| c.value.clone()).unwrap_or(Val::Empty) }

    /// (columns, rows) in use: one past the last column, the last row.
    pub fn used(&self) -> (u32, u32) {
        let rows = self.rows.iter().rev().find(|(_, r)| !r.cells.is_empty()).map(|(n, _)| *n).unwrap_or(0);
        let cols = self.rows.values().filter_map(|r| r.cells.keys().next_back()).max().map(|c| c + 1).unwrap_or(0);
        (cols, rows)
    }

    fn sheet_xml(&self) -> String {
        let mut body = String::new();
        for (n, r) in &self.rows {
            if r.cells.is_empty() && r.open.is_empty() { continue }
            let open = if r.open.is_empty() { format!("<row r=\"{n}\">") } else { r.open.clone() };
            if r.cells.is_empty() { body.push_str(&format!("{}/>", open.trim_end_matches('>').trim_end_matches('/'))); continue }
            body.push_str(&open);
            for (c, cell) in &r.cells { body.push_str(&cell.xml(*c, *n)) }
            body.push_str("</row>");
        }
        format!("{}{body}{}", self.head, self.tail)
    }

    /// Works formulas out again (several passes, for formulas that read formulas).
    fn recalc(&mut self) {
        let formulas: Vec<(u32, u32, String)> = self.rows.iter().flat_map(|(r, row)| row.cells.iter().filter(|(_, c)| !c.locked).filter_map(|(c, cell)| cell.formula.clone().map(|f| (*c, *r, f)))).collect();
        for _ in 0..8 {
            let mut moved = false;
            for (c, r, f) in &formulas {
                let snapshot = &*self;
                let get = |cc: u32, rr: u32| if (cc, rr) == (*c, *r) { Val::Err("#REF!".into()) } else { snapshot.value(cc, rr) };
                let Ok(v) = eval(f, &get) else { continue };
                let cell = self.rows.get_mut(r).unwrap().cells.get_mut(c).unwrap();
                if cell.value != v { cell.value = v; cell.raw = None; moved = true; self.changed = true; }
            }
            if !moved { break }
        }
    }
}

impl Book {
    pub fn blank() -> Book { Book::from_parts(blank_parts(), Format::Xlsx).expect("template") }

    pub fn open(path: &Path) -> Result<Book, String> {
        let format = Format::of(path).ok_or("Sheets opens .xlsx, .csv and .tsv files.")?;
        let bytes = std::fs::read(path).map_err(|e| format!("Couldn't open it: {e}"))?;
        match format {
            Format::Xlsx => Book::from_parts(read_zip(&bytes).map_err(|_| "This isn't an Excel file PineOS can read (it may be an old .xls or damaged).".to_string())?, Format::Xlsx),
            f => {
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Sheet1".into());
                Ok(Book::from_rows(&name, &csv_rows(&String::from_utf8_lossy(&bytes), if f == Format::Tsv { '\t' } else { ',' }), f))
            }
        }
    }

    /// A one-sheet book from rows of typed text (CSV, or what Joy writes).
    pub fn from_rows(name: &str, rows: &[Vec<String>], format: Format) -> Book {
        let mut b = Book::blank();
        b.format = format;
        let name: String = name.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect();
        let name = if name.trim().is_empty() { "Sheet1".to_string() } else { name };
        if let Some(wb) = b.part(&b.wb_part.clone()) { let wb = wb.replacen("name=\"Sheet1\"", &format!("name=\"{}\"", escape(&name)), 1); let p = b.wb_part.clone(); b.set_part(&p, wb.into_bytes()); }
        b.sheets[0].name = name;
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                if text.is_empty() { continue }
                // CSV text stays as it is; numbers become numbers.
                let (f, v) = if format == Format::Xlsx { typed(text) } else { match typed(text) { (Some(_), _) => (None, Val::Text(text.clone())), x => x } };
                b.put(0, c as u32, r as u32 + 1, f, v);
            }
        }
        b.sheets[0].recalc();
        b
    }

    fn part(&self, name: &str) -> Option<String> { self.parts.iter().find(|(n, _)| n == name).map(|(_, b)| String::from_utf8_lossy(b).into_owned()) }
    fn set_part(&mut self, name: &str, b: Vec<u8>) {
        match self.parts.iter_mut().find(|(n, _)| n == name) { Some(p) => p.1 = b, None => self.parts.push((name.to_string(), b)) }
    }

    fn rels_of(&self, part: &str) -> Vec<(String, String, String)> {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let rn = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let rels = self.part(&rn).unwrap_or_default();
        let mut out = Vec::new();
        let mut at = 0;
        while let Some((s, e)) = find_elem(&rels, at, "Relationship") {
            at = e;
            let r = &rels[s..e];
            let (Some(id), Some(ty), Some(t)) = (attr(r, "Id"), attr(r, "Type"), attr(r, "Target")) else { continue };
            let full = if let Some(a) = t.strip_prefix('/') { a.to_string() } else { norm(&if dir.is_empty() { t.to_string() } else { format!("{dir}/{t}") }) };
            out.push((id.to_string(), ty.to_string(), full));
        }
        out
    }

    fn from_parts(parts: Vec<(String, Vec<u8>)>, format: Format) -> Result<Book, String> {
        let mut b = Book { parts, wb_part: String::new(), sheets: Vec::new(), dates: HashSet::new(), dfmt: BTreeMap::new(), pcts: HashSet::new(), nfmt: BTreeMap::new(), format };
        b.wb_part = b.rels_of("").into_iter().find(|r| r.1.ends_with("/officeDocument")).map(|r| r.2).unwrap_or_else(|| "xl/workbook.xml".into());
        let wb = b.part(&b.wb_part).ok_or("This file has no workbook inside.")?;
        let rels = b.rels_of(&b.wb_part.clone());
        let shared: Vec<String> = rels.iter().find(|r| r.1.ends_with("/sharedStrings")).and_then(|r| b.part(&r.2)).map(|sx| {
            let mut v = Vec::new();
            let mut at = 0;
            while let Some((s, e)) = find_elem(&sx, at, "si") { at = e; v.push(text_of(&sx[s..e])) }
            v
        }).unwrap_or_default();
        if let Some(st) = rels.iter().find(|r| r.1.ends_with("/styles")).and_then(|r| b.part(&r.2)) { b.read_styles(&st) }
        let mut at = 0;
        while let Some((s, e)) = find_elem(&wb, at, "sheet") {
            at = e;
            let el = &wb[s..e];
            let name = unescape(attr(el, "name").unwrap_or("Sheet"));
            let Some(rid) = attr(el, "r:id") else { continue };
            let Some(part) = rels.iter().find(|r| r.0 == rid && r.1.ends_with("/worksheet")).map(|r| r.2.clone()) else { continue };
            let Some(xml) = b.part(&part) else { continue };
            b.sheets.push(Sheet::parse(&name, &part, &xml, &shared)?);
        }
        if b.sheets.is_empty() { return Err("This workbook has no sheets PineOS can show (charts only?).".into()) }
        Ok(b)
    }

    fn read_styles(&mut self, st: &str) {
        let mut custom: BTreeMap<u32, String> = BTreeMap::new();
        let mut at = 0;
        while let Some((s, e)) = find_elem(st, at, "numFmt") {
            at = e;
            let el = &st[s..e];
            if let (Some(id), Some(code)) = (attr(el, "numFmtId").and_then(|v| v.parse().ok()), attr(el, "formatCode")) { custom.insert(id, unescape(code).to_lowercase()); }
        }
        let Some((cs, ce)) = find_elem(st, 0, "cellXfs") else { return };
        let xfs = &st[cs..ce];
        let mut at = 0;
        let mut i = 0u32;
        while let Some((s, e)) = find_elem(xfs, at, "xf") {
            at = e;
            let id: u32 = attr(&xfs[s..e], "numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0);
            let code = custom.get(&id).cloned().unwrap_or_default();
            let code_plain: String = { let mut q = false; code.chars().filter(|c| { if *c == '"' { q = !q; return false } !q }).collect() };
            if (14..=22).contains(&id) || (45..=47).contains(&id) || (code_plain.contains('y') || (code_plain.contains('d') && code_plain.contains('m')) || code_plain.contains("h:mm")) { self.dates.insert(i); if let Some(f) = date_look(&code) { self.dfmt.insert(i, f); } }
            else if id == 9 || id == 10 || code_plain.contains('%') { self.pcts.insert(i); if id == 10 { self.nfmt.insert(i, (Some(2), false, String::new())); } else if let Some(f) = num_look(&code) { self.nfmt.insert(i, f); } }
            else if let Some(f) = match id { 2 => Some((Some(2), false, String::new())), 3 => Some((Some(0), true, String::new())), 4 => Some((Some(2), true, String::new())),
                5 | 6 | 37 | 38 => Some((Some(0), true, "$".into())), 7 | 8 | 39 | 40 | 44 => Some((Some(2), true, "$".into())), _ => num_look(&code) } { self.nfmt.insert(i, f); }
            i += 1;
        }
    }

    /// How a cell looks: dates as dates, percents as percents.
    pub fn shown(&self, sheet: usize, col: u32, row: u32) -> String {
        let Some(c) = self.sheets.get(sheet).and_then(|s| s.get(col, row)) else { return String::new() };
        let style: u32 = c.style.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
        match &c.value {
            Val::Num(n) if self.dates.contains(&style) => match self.dfmt.get(&style) { Some(f) => date_as(*n, f).unwrap_or_else(|| excel_date(*n)), None => excel_date(*n) },
            Val::Num(n) if self.pcts.contains(&style) => match self.nfmt.get(&style) { Some(&(d, _, _)) => format!("{}%", fixed(n * 100.0, d, false)), None => format!("{}%", fmt_num((n * 10000.0).round() / 100.0)) },
            Val::Num(n) if self.nfmt.contains_key(&style) => { let (d, sep, cur) = &self.nfmt[&style]; let t = fixed(n.abs(), *d, *sep); if *n < 0.0 { format!("-{cur}{t}") } else { format!("{cur}{t}") } }
            Val::Num(n) => { let s = fmt_num(*n); if s.contains('.') && s.len() > 12 { fmt_num((n * 1e6).round() / 1e6) } else { s } }
            v => v.text(),
        }
    }

    /// What the editor shows for a cell: its formula, or its value.
    pub fn input(&self, sheet: usize, col: u32, row: u32) -> String {
        match self.sheets.get(sheet).and_then(|s| s.get(col, row)) {
            Some(c) => match &c.formula { Some(f) => format!("={f}"), None => match &c.value { Val::Num(_) => self.shown(sheet, col, row).trim_end_matches('%').to_string() + if self.shown(sheet, col, row).ends_with('%') { "%" } else { "" }, v => v.text() } },
            None => String::new(),
        }
    }

    fn put(&mut self, sheet: usize, col: u32, row: u32, formula: Option<String>, value: Val) {
        let s = &mut self.sheets[sheet];
        s.changed = true;
        let r = s.rows.entry(row).or_default();
        // A row's `spans` is only a hint, and it would be wrong now.
        if let Some(p) = r.open.find(" spans=\"") { if let Some(e) = r.open[p + 8..].find('"') { r.open.replace_range(p..p + 8 + e + 1, "") } }
        if formula.is_none() && value == Val::Empty {
            // Keep a styled empty cell (borders, fill), drop a plain one.
            match r.cells.get_mut(&col) {
                Some(c) if c.style.is_some() => { c.formula = None; c.value = Val::Empty; c.raw = None; }
                _ => { r.cells.remove(&col); }
            }
            return;
        }
        let style = r.cells.get(&col).and_then(|c| c.style.clone());
        r.cells.insert(col, Cell { raw: None, style, value, formula, locked: false });
    }

    /// Changes one cell from typed text ("12", "=SUM(A1:A3)", "hello").
    pub fn set(&mut self, sheet: usize, col: u32, row: u32, text: &str) -> Result<(), String> {
        let s = self.sheets.get(sheet).ok_or("No such sheet")?;
        if s.get(col, row).is_some_and(|c| c.locked) { return Err("That cell is part of a shared formula. Change it in Excel on the PC, or ask Joy.".into()) }
        let (f, v) = typed(text);
        if let Some(f) = &f {
            if let Err(e) = lex(f) { if e != "other sheets" { return Err(format!("That formula has a mistake: {e}")) } }
            if refs(f).contains(&(col, row)) { return Err("A formula can't use its own cell.".into()) }
        }
        let v = if self.format != Format::Xlsx && f.is_some() { Val::Text(text.trim().to_string()) } else { v };
        let f = if self.format != Format::Xlsx { None } else { f };
        // A date typed into a date cell: keep it as text (Excel reads it on open).
        self.put(sheet, col, row, f, v);
        self.sheets[sheet].recalc();
        Ok(())
    }

    pub fn add_sheet(&mut self, name: &str) -> usize {
        let mut n = name.trim().chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect::<String>();
        if n.is_empty() { n = format!("Sheet{}", self.sheets.len() + 1) }
        let base = n.clone();
        let mut k = 2;
        while self.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&n)) { n = format!("{base} ({k})"); k += 1 }
        self.sheets.push(Sheet::blank(&n));
        self.sheets.len() - 1
    }

    /// Rows of shown values (for Joy and for CSV).
    pub fn grid(&self, sheet: usize) -> Vec<Vec<String>> {
        let Some(s) = self.sheets.get(sheet) else { return vec![] };
        let (cols, rows) = s.used();
        (1..=rows).map(|r| (0..cols).map(|c| self.shown(sheet, c, r)).collect()).collect()
    }

    pub fn to_bytes(&mut self) -> Result<Vec<u8>, String> {
        match self.format {
            Format::Csv | Format::Tsv => {
                let sep = if self.format == Format::Tsv { '\t' } else { ',' };
                let s = self.sheets.first().ok_or("empty")?;
                let (cols, rows) = s.used();
                let mut out = String::new();
                for r in 1..=rows {
                    let line: Vec<String> = (0..cols).map(|c| csv_field(&s.value(c, r).text(), sep)).collect();
                    out.push_str(line.join(&sep.to_string()).trim_end_matches(sep));
                    out.push_str("\r\n");
                }
                return Ok(out.into_bytes());
            }
            Format::Xlsx => {}
        }
        if self.sheets.iter().any(|s| s.changed) { self.write_parts()? }
        write_zip(&self.parts)
    }

    fn write_parts(&mut self) -> Result<(), String> {
        // New sheets get a part, a relationship, a content type and a <sheet>.
        let wb_part = self.wb_part.clone();
        let wb_dir = wb_part.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
        let wb_rels_name = if wb_dir.is_empty() { "_rels/workbook.xml.rels".to_string() } else { format!("{wb_dir}/_rels/{}.rels", wb_part.rsplit('/').next().unwrap()) };
        let mut wb = self.part(&wb_part).unwrap_or_default();
        for i in 0..self.sheets.len() {
            if !self.sheets[i].part.is_empty() { continue }
            let mut n = 1;
            while self.parts.iter().any(|(p, _)| *p == format!("{wb_dir}/worksheets/sheet{n}.xml")) { n += 1 }
            let part = format!("{wb_dir}/worksheets/sheet{n}.xml");
            let mut rels = self.part(&wb_rels_name).unwrap_or_default();
            let mut k = 1;
            while rels.contains(&format!("Id=\"rIdPine{k}\"")) { k += 1 }
            if let Some(p) = rels.rfind("</Relationships>") { rels.insert_str(p, &format!("<Relationship Id=\"rIdPine{k}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>")) }
            self.set_part(&wb_rels_name, rels.into_bytes());
            let mut ct = self.part("[Content_Types].xml").unwrap_or_default();
            if let Some(p) = ct.rfind("</Types>") { ct.insert_str(p, &format!("<Override PartName=\"/{part}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>")) }
            self.set_part("[Content_Types].xml", ct.into_bytes());
            let max_id = { let mut m = 0u32; let mut at = 0; while let Some((s, e)) = find_elem(&wb, at, "sheet") { at = e; m = m.max(attr(&wb[s..e], "sheetId").and_then(|v| v.parse().ok()).unwrap_or(0)) } m };
            if let Some(p) = wb.find("</sheets>") { wb.insert_str(p, &format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rIdPine{k}\"/>", escape(&self.sheets[i].name), max_id + 1)) }
            if !wb.contains("xmlns:r=") { wb = wb.replacen("<workbook ", "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ", 1) }
            self.sheets[i].part = part;
        }
        // Excel works every formula out again on open, and the old calc chain goes.
        match find_elem(&wb, 0, "calcPr") {
            Some((s, e)) => {
                let el = wb[s..e].to_string();
                if !el.contains("fullCalcOnLoad") { wb.replace_range(s..e, &el.replacen("<calcPr", "<calcPr fullCalcOnLoad=\"1\"", 1)) }
            }
            None => {
                let after = ["oleSize", "customWorkbookViews", "pivotCaches", "smartTagPr", "smartTagTypes", "webPublishing", "fileRecoveryPr", "webPublishObjects", "extLst"];
                let at = after.iter().filter_map(|n| find_elem(&wb, 0, n).map(|(s, _)| s)).min().or_else(|| wb.rfind("</workbook>")).unwrap_or(wb.len());
                wb.insert_str(at, "<calcPr fullCalcOnLoad=\"1\"/>");
            }
        }
        self.set_part(&wb_part, wb.into_bytes());
        if let Some(chain) = self.rels_of(&wb_part).into_iter().find(|r| r.1.ends_with("/calcChain")) {
            self.parts.retain(|(n, _)| *n != chain.2);
            if let Some(mut rels) = self.part(&wb_rels_name) {
                let mut at = 0;
                while let Some((s, e)) = find_elem(&rels, at, "Relationship") {
                    if attr(&rels[s..e], "Id") == Some(chain.0.as_str()) { rels.replace_range(s..e, ""); break }
                    at = e;
                }
                self.set_part(&wb_rels_name, rels.into_bytes());
            }
            if let Some(mut ct) = self.part("[Content_Types].xml") {
                let pat = format!("PartName=\"/{}\"", chain.2);
                if let Some(p) = ct.find(&pat) { let s = ct[..p].rfind('<').unwrap_or(p); let e = ct[p..].find("/>").map(|e| p + e + 2).unwrap_or(p); ct.replace_range(s..e, "") }
                self.set_part("[Content_Types].xml", ct.into_bytes());
            }
        }
        for i in 0..self.sheets.len() {
            if !self.sheets[i].changed { continue }
            let xml = self.sheets[i].sheet_xml();
            let part = self.sheets[i].part.clone();
            self.set_part(&part, xml.into_bytes());
        }
        Ok(())
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let b = self.to_bytes()?;
        if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = path.with_file_name(format!(".{}.saving", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        std::fs::write(&tmp, b).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Couldn't save: {e}"))
    }
}

impl Sheet {
    fn parse(name: &str, part: &str, xml: &str, shared: &[String]) -> Result<Sheet, String> {
        let (ds, de) = find_elem(xml, 0, "sheetData").ok_or("A sheet has no cells part")?;
        let el = &xml[ds..de];
        let self_closing = el.ends_with("/>") && !el.contains("</sheetData>");
        let (head, tail, body) = if self_closing {
            (format!("{}<sheetData>", &xml[..ds]), format!("</sheetData>{}", &xml[de..]), "")
        } else {
            let open_end = ds + el.find('>').unwrap() + 1;
            let close = ds + el.rfind("</sheetData>").unwrap();
            (xml[..open_end].to_string(), xml[close..].to_string(), &xml[open_end..close])
        };
        let mut rows = BTreeMap::new();
        for (a, b) in children(body) {
            let r = &body[a..b];
            if tag_name(r) != "row" { continue }
            let open = r[..r.find('>').unwrap_or(0) + 1].to_string();
            let open = if open.ends_with("/>") { format!("{}>", open.trim_end_matches("/>")) } else { open };
            let mut cells = BTreeMap::new();
            let rin = inner(r);
            let mut n_row = attr(r, "r").and_then(|v| v.parse::<u32>().ok());
            for (x, y) in children(rin) {
                let c = &rin[x..y];
                if tag_name(c) != "c" { continue }
                if let Some((col, row, cell)) = parse_cell(c, shared) { n_row.get_or_insert(row); cells.insert(col, cell); }
            }
            let Some(n) = n_row else { continue };
            rows.insert(n, Row { open, cells });
        }
        Ok(Sheet { name: name.into(), part: part.into(), head, tail, rows, changed: false })
    }
}

/// A number format code's look: decimals, thousands commas, currency sign.
fn num_look(code: &str) -> Option<(Option<usize>, bool, String)> {
    let first = code.split(';').next().unwrap_or("");
    let plain: String = { let mut q = false; let mut br = false; first.chars().filter(|c| { match c { '"' => { q = !q; false } '[' => { br = true; false } ']' => { br = false; false } _ => !q && !br } }).collect() };
    if !plain.contains('0') && !plain.contains('#') { return None }
    let decimals = plain.split_once('.').map(|(_, d)| d.chars().take_while(|c| *c == '0' || *c == '#').filter(|c| *c == '0').count());
    let sep = plain.contains(',');
    let tagged = first.split_once("[$").and_then(|(_, r)| r.split(['-', ']']).next()).filter(|s| !s.is_empty());
    let cur = tagged.map(str::to_string).or_else(|| ["€", "£", "¥", "₹", "$"].iter().find(|c| first.contains(*c)).map(|c| c.to_string())).unwrap_or_default();
    Some((Some(decimals.unwrap_or(0)), sep, cur))
}

/// `n` with `d` decimals (as many as needed when None) and optional thousands commas.
fn fixed(n: f64, d: Option<usize>, sep: bool) -> String {
    let s = match d { Some(d) => format!("{n:.d$}"), None => fmt_num(n) };
    if !sep { return s }
    let (int, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((s.clone(), String::new()));
    let (neg, digits) = int.strip_prefix('-').map(|d| (true, d.to_string())).unwrap_or((false, int.clone()));
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() { if i > 0 && (digits.len() - i) % 3 == 0 { out.push(',') } out.push(ch) }
    format!("{}{out}{frac}", if neg { "-" } else { "" })
}

fn norm(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for s in p.split('/') { match s { ".." => { out.pop(); } "." | "" => {} s => out.push(s) } }
    out.join("/")
}

/// An Excel custom date code (lowercased) as a chrono format string.
fn date_look(code: &str) -> Option<String> {
    let first = code.split(';').next().unwrap_or("");
    let ch: Vec<char> = first.chars().collect();
    let ampm = first.contains("am/pm") || first.contains("a/p");
    let mut out = String::new();
    let mut i = 0;
    let mut last_h = false;
    let run = |i: usize, c: char| ch[i..].iter().take_while(|x| **x == c).count();
    while i < ch.len() {
        let c = ch[i];
        match c {
            '"' => { i += 1; while i < ch.len() && ch[i] != '"' { if ch[i] == '%' { out.push('%') } out.push(ch[i]); i += 1 } i += 1; continue }
            '\\' => { if let Some(n) = ch.get(i + 1) { if *n == '%' { out.push('%') } out.push(*n) } i += 2; continue }
            '[' => { while i < ch.len() && ch[i] != ']' { i += 1 } i += 1; continue }
            '_' | '*' => { i += 2; continue }
            'y' => { let n = run(i, 'y'); out.push_str(if n <= 2 { "%y" } else { "%Y" }); i += n; continue }
            'd' => { let n = run(i, 'd'); out.push_str(match n { 1 => "%-d", 2 => "%d", 3 => "%a", _ => "%A" }); i += n; continue }
            'h' => { let n = run(i, 'h'); out.push_str(match (ampm, n) { (true, 1) => "%-I", (true, _) => "%I", (false, 1) => "%-H", _ => "%H" }); i += n; last_h = true; continue }
            's' => { let n = run(i, 's'); out.push_str("%S"); i += n; continue }
            'm' => {
                let n = run(i, 'm');
                let next_s = ch[i + n..].iter().find(|x| x.is_alphabetic()).map_or(false, |x| *x == 's');
                if n <= 2 && (last_h || next_s) { out.push_str("%M") } else { out.push_str(match n { 1 => "%-m", 2 => "%m", 3 => "%b", 5 => "%b", _ => "%B" }) }
                last_h = false; i += n; continue
            }
            'a' if first[first.char_indices().nth(i).map_or(0, |x| x.0)..].starts_with("am/pm") => { out.push_str("%p"); i += 5; continue }
            'a' if first[first.char_indices().nth(i).map_or(0, |x| x.0)..].starts_with("a/p") => { out.push_str("%p"); i += 3; continue }
            '0' | '.' if out.ends_with("%S") => { while i < ch.len() && (ch[i] == '0' || ch[i] == '.') { i += 1 } continue }
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
        i += 1;
    }
    if out.contains('%') { Some(out) } else { None }
}

/// An Excel date number in a chrono format.
fn date_as(n: f64, f: &str) -> Option<String> {
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?.and_hms_opt(0, 0, 0)?;
    let t = base.checked_add_signed(chrono::Duration::seconds((n * 86400.0).round() as i64))?;
    use std::fmt::Write;
    let mut s = String::new();
    write!(s, "{}", t.format(f)).ok()?;
    Some(s)
}

/// An Excel date number as "Mar 3, 2026" (with a time when it has one).
pub fn excel_date(n: f64) -> String {
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap();
    let days = n.floor() as i64;
    let Some(d) = base.checked_add_signed(chrono::Duration::days(days)) else { return fmt_num(n) };
    let secs = ((n - n.floor()) * 86400.0).round() as u32;
    if n.floor() == 0.0 && secs > 0 {
        return chrono::NaiveTime::from_num_seconds_from_midnight_opt(secs.min(86399), 0).map(|t| t.format("%-I:%M %p").to_string()).unwrap_or_default();
    }
    if secs > 0 { format!("{} {}", d.format("%b %-d, %Y"), chrono::NaiveTime::from_num_seconds_from_midnight_opt(secs.min(86399), 0).map(|t| t.format("%-I:%M %p").to_string()).unwrap_or_default()) } else { d.format("%b %-d, %Y").to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excel_like() -> Vec<u8> {
        // Shaped like Excel's own: shared strings, styles with a date format,
        // a shared formula, a calc chain, two sheets and a chart part.
        let mut parts = blank_parts();
        let ct = String::from_utf8(parts[0].1.clone()).unwrap().replace("</Types>", "<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/><Override PartName=\"/xl/calcChain.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml\"/><Override PartName=\"/xl/worksheets/sheet2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>");
        parts[0].1 = ct.into_bytes();
        let set = |parts: &mut Vec<(String, Vec<u8>)>, n: &str, s: String| match parts.iter_mut().find(|p| p.0 == n) { Some(p) => p.1 = s.into_bytes(), None => parts.push((n.into(), s.into_bytes())) };
        set(&mut parts, "xl/workbook.xml", format!(r#"<workbook {SS_NS}><bookViews/><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/><sheet name="Notes &amp; more" sheetId="2" r:id="rId4"/></sheets><calcPr calcId="191029"/></workbook>"#));
        set(&mut parts, "xl/_rels/workbook.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/></Relationships>"#.into());
        set(&mut parts, "xl/sharedStrings.xml", format!(r#"<sst {SS_NS} count="4" uniqueCount="4"><si><t>Item</t></si><si><t>Cost</t></si><si><r><t>Rent</t></r><r><rPr><b/></rPr><t> &amp; bills</t></r></si><si><t>Food</t></si></sst>"#));
        set(&mut parts, "xl/styles.xml", format!(r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="2"><numFmt numFmtId="164" formatCode="mmm d, yyyy"/><numFmt numFmtId="165" formatCode="&quot;$&quot;#,##0.00"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellXfs count="4"><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="9"/><xf numFmtId="165"/></cellXfs></styleSheet>"#));
        set(&mut parts, "xl/worksheets/sheet1.xml", format!(r#"<worksheet {SS_NS}><dimension ref="A1:C5"/><sheetData><row r="1" spans="1:3"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" s="1"><v>46000</v></c></row><row r="2" spans="1:3"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>1200</v></c><c r="C2"><f>B2*2</f><v>2400</v></c></row><row r="3"><c r="A3" t="s"><v>3</v></c><c r="B3" s="3"><v>300.5</v></c><c r="C3"><f t="shared" ref="C3:C4" si="0">B3*2</f><v>601</v></c></row><row r="4"><c r="C4"><f t="shared" si="0"/><v>0</v></c></row><row r="5"><c r="A5" t="str"><f>"Total"</f><v>Total</v></c><c r="B5"><f>SUM(B2:B4)</f><v>1500.5</v></c><c r="C5" s="2"><f>B3/B5</f><v>0.2</v></c><c r="D5"><f>VLOOKUP(A1,A1:B3,2)</f><v>42</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A6:B6"/></mergeCells></worksheet>"#));
        set(&mut parts, "xl/worksheets/sheet2.xml", format!(r#"<worksheet {SS_NS}><sheetData/></worksheet>"#));
        set(&mut parts, "xl/calcChain.xml", r#"<calcChain xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><c r="C2" i="1"/></calcChain>"#.into());
        parts.push(("xl/charts/chart1.xml".into(), b"<chart/>".to_vec()));
        write_zip(&parts).unwrap()
    }

    fn reopen(b: &mut Book) -> Book { Book::from_parts(read_zip(&b.to_bytes().unwrap()).unwrap(), Format::Xlsx).unwrap() }

    #[test]
    fn reads_excel_files() {
        let b = Book::from_parts(read_zip(&excel_like()).unwrap(), Format::Xlsx).unwrap();
        assert_eq!(b.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Budget", "Notes & more"]);
        assert_eq!(b.shown(0, 0, 2), "Rent & bills", "rich shared strings");
        assert_eq!(b.shown(0, 2, 1), "Dec 9, 2025", "date format");
        assert_eq!(b.shown(0, 2, 5), "20%", "percent format");
        assert_eq!(b.shown(0, 1, 3), "$300.50", "currency format");
        assert_eq!(date_look("yyyy-mm-dd").as_deref(), Some("%Y-%m-%d"));
        assert_eq!(date_as(46350.0, "%Y-%m-%d").as_deref(), Some("2026-11-24"));
        assert_eq!(date_look("dd/mm/yyyy h:mm am/pm").as_deref(), Some("%d/%m/%Y %-I:%M %p"));
        assert_eq!(date_look("[$-409]mmmm d, yyyy;@").as_deref(), Some("%B %-d, %Y"));
        assert_eq!(date_look("mmm d, yyyy").as_deref(), Some("%b %-d, %Y"));
        assert_eq!(b.input(0, 1, 5), "=SUM(B2:B4)");
        assert_eq!(b.shown(0, 0, 5), "Total");
        assert!(b.sheets[0].get(2, 4).unwrap().locked, "shared formula part");
        assert_eq!(b.sheets[0].used(), (4, 5));
    }

    #[test]
    fn edits_recalc_and_keep_the_rest() {
        let mut b = Book::from_parts(read_zip(&excel_like()).unwrap(), Format::Xlsx).unwrap();
        let untouched = b.sheets[0].get(0, 1).unwrap().raw.clone().unwrap();
        b.set(0, 1, 2, "1,300").unwrap();
        assert_eq!(b.shown(0, 2, 2), "2600", "formula that reads it worked out again");
        assert_eq!(b.shown(0, 1, 5), "1600.5", "SUM worked out again");
        assert_eq!(b.shown(0, 3, 5), "42", "a function the phone can't do keeps Excel's value");
        assert!(b.set(0, 2, 4, "5").is_err(), "shared formula cells are locked");
        assert!(b.set(0, 4, 4, "=E4+1").is_err(), "no formula of its own cell");
        b.set(0, 4, 7, "=SUM(B2:B3)&\" total\"").unwrap();
        b.set(0, 0, 9, "New row").unwrap();
        let mut b2 = reopen(&mut b);
        assert_eq!(b2.sheets[0].get(0, 1).unwrap().raw.as_deref(), Some(untouched.as_str()), "untouched cells byte for byte");
        assert_eq!(b2.shown(0, 4, 7), "1600.5 total");
        assert_eq!(b2.shown(0, 0, 9), "New row");
        let z = read_zip(&b2.to_bytes().unwrap()).unwrap();
        assert!(z.iter().any(|p| p.0 == "xl/charts/chart1.xml"), "charts kept");
        assert!(!z.iter().any(|p| p.0 == "xl/calcChain.xml"), "calc chain dropped");
        let wb = String::from_utf8(z.iter().find(|p| p.0 == "xl/workbook.xml").unwrap().1.clone()).unwrap();
        assert!(wb.contains("fullCalcOnLoad=\"1\""));
        let ct = String::from_utf8(z[0].1.clone()).unwrap();
        assert!(!ct.contains("calcChain") && z[0].0 == "[Content_Types].xml");
        let s1 = String::from_utf8(z.iter().find(|p| p.0 == "xl/worksheets/sheet1.xml").unwrap().1.clone()).unwrap();
        assert!(s1.contains("<mergeCells count=\"1\">"), "the rest of the sheet kept");
        assert!(!s1.contains("<row r=\"2\" spans"), "changed rows lose their spans hint");
        b2.set(0, 0, 9, "").unwrap();
        assert_eq!(b2.sheets[0].used(), (5, 7), "clearing a cell");
    }

    #[test]
    fn new_books_sheets_and_csv() {
        let rows = vec![vec!["Name".to_string(), "Score".into()], vec!["Ann".into(), "9".into()], vec!["Bo, Jr".into(), "7".into()], vec!["Avg".into(), "=AVERAGE(B2:B3)".into()]];
        let mut b = Book::from_rows("Scores", &rows, Format::Xlsx);
        assert_eq!(b.shown(0, 1, 4), "8");
        let i = b.add_sheet("Notes");
        b.set(i, 0, 1, "hello").unwrap();
        let b2 = reopen(&mut b);
        assert_eq!(b2.sheets.len(), 2);
        assert_eq!(b2.sheets[0].name, "Scores", "the first sheet's name is saved");
        assert_eq!(b2.shown(1, 0, 1), "hello");
        let mut c = Book::from_rows("t", &csv_rows("a,b\n\"x, \"\"y\"\"\",2\n=1+1,3\n", ','), Format::Csv);
        assert_eq!(c.shown(0, 0, 3), "=1+1", "CSV text isn't run as a formula");
        c.set(0, 1, 2, "5").unwrap();
        assert_eq!(String::from_utf8(c.to_bytes().unwrap()).unwrap(), "a,b\r\n\"x, \"\"y\"\"\",5\r\n=1+1,3\r\n");
    }

    #[test]
    fn formulas() {
        let get = |c: u32, r: u32| match (c, r) { (0, 1) => Val::Num(2.0), (0, 2) => Val::Num(3.0), (0, 3) => Val::Text("x".into()), _ => Val::Empty };
        let e = |f: &str| eval(f, &get).map(|v| v.text()).unwrap_or_else(|e| format!("ERR {e}"));
        assert_eq!(e("1+2*3^2"), "19");
        assert_eq!(e("SUM(A1:A3)"), "5");
        assert_eq!(e("COUNT(A1:A4)"), "2");
        assert_eq!(e("COUNTA(A1:A4)"), "3");
        assert_eq!(e("IF(A1>1,\"big\",\"small\")"), "big");
        assert_eq!(e("ROUND(10/3,2)"), "3.33");
        assert_eq!(e("A1/0"), "#DIV/0!");
        assert_eq!(e("IFERROR(A1/0,0)"), "0");
        assert_eq!(e("-A1+50%"), "-1.5");
        assert_eq!(e("A3&\"y\""), "xy");
        assert!(e("Sheet2!A1").starts_with("ERR"));
        assert!(e("VLOOKUP(1,A1:A2,1)").starts_with("ERR"));
        assert_eq!(typed("$1,200.50"), (None, Val::Num(1200.5)));
        assert_eq!(typed("15%"), (None, Val::Num(0.15)));
        assert_eq!(typed("=a1*2").0.as_deref(), Some("a1*2"));
        assert_eq!(typed("Main St 12"), (None, Val::Text("Main St 12".into())));
        assert_eq!(col_name(0), "A"); assert_eq!(col_name(27), "AB"); assert_eq!(parse_ref("$AB$12"), Some((27, 12)));
        assert_eq!(excel_date(46000.0), "Dec 9, 2025");
        assert_eq!(num_look("\"$\"#,##0.00"), Some((Some(2), true, "$".into())));
        assert_eq!(num_look("[$€-407]#,##0.0;-#,##0.0"), Some((Some(1), true, "€".into())));
        assert_eq!(fixed(1234567.5, Some(2), true), "1,234,567.50");
        assert_eq!(fixed(85.5, Some(2), false), "85.50");
    }
}
