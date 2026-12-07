//! Sheets: Excel spreadsheets and CSV on the phone, no Office account
//! needed. The phone side of JoyCreate's Sheets studio (GridCraft).
//!
//! Opens .xlsx, .csv and .tsv files from the phone's Documents and
//! Downloads, shows the grid (dates and percents as Excel shows them), and
//! lets you change any cell: a number, text, or a formula like
//! `=SUM(B2:B9)`. Formulas that read it are worked out again. Every change is
//! saved at once; Undo steps back. Joy makes, reads and fills spreadsheets
//! through the same methods, and a Done card opens what ATOM made here.
use crate::writer::{human, import_picked, mtime, safe_stem, FOLDERS};
use crate::xlsx::{self, cell_name, col_name, parse_ref, Book, Format};
use crate::{arg_str, arg_u64, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FileRow { pub path: String, pub name: String, pub folder: String, pub when: String, pub size: String, pub kind: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CellView { pub t: String, #[serde(default)] pub num: bool, #[serde(default)] pub f: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RowView { pub n: u32, pub cells: Vec<CellView> }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Selected { pub cell: String, pub col: u32, pub row: u32, pub input: String, pub shown: String, pub locked: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenBook {
    pub path: String,
    pub name: String,
    pub format: String,
    pub tabs: Vec<String>,
    pub tab: usize,
    pub cols: Vec<String>,
    /// Each column's width, in characters, from what's in it.
    pub widths: Vec<u32>,
    pub rows: Vec<RowView>,
    pub sel: Option<Selected>,
    pub can_undo: bool,
    pub ver: u64,
    pub saved: String,
    /// The sheet goes on past what's drawn.
    pub more: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SheetsView { pub query: String, pub files: Vec<FileRow>, pub open: Option<OpenBook>, pub error: Option<String> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Sheets {
    pub recent: Vec<String>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    book: Option<Open>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    error: Option<String>,
}

#[derive(Debug)]
struct Open { rel: String, book: Book, tab: usize, sel: Option<(u32, u32)>, undo: Vec<Book>, ver: u64, saved: i64 }

const MAX_COLS: u32 = 40;
const MAX_ROWS: u32 = 400;

impl Sheets {
    pub fn set_root(&mut self, root: PathBuf) { self.root = root }
    pub fn inner(&self) -> bool { self.book.is_some() }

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

    fn find(&self, a: &Value) -> Result<String, String> {
        if let Some(p) = arg_str(a, "path").filter(|p| !p.trim().is_empty()) {
            let full = self.inside(p);
            if full.is_file() { return Ok(self.rel(&full)) }
            return Err(format!("There's no spreadsheet at {p}"));
        }
        let q = arg_str(a, "query").or_else(|| arg_str(a, "title")).or_else(|| arg_str(a, "name"));
        let q = match q { Some(q) if !q.trim().is_empty() => q.trim().to_lowercase(), _ => {
            return self.book.as_ref().map(|o| o.rel.clone()).ok_or_else(|| "Which spreadsheet?".to_string())
        } };
        let files = self.files();
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        files.iter().find(|(p, _)| stem(p) == q || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == q))
            .or_else(|| files.iter().find(|(p, _)| stem(p).contains(&q)))
            .or_else(|| { let w: Vec<&str> = q.split_whitespace().collect(); files.iter().find(|(p, _)| { let s = stem(p); w.iter().all(|x| s.contains(x)) }) })
            .map(|(p, _)| self.rel(p))
            .ok_or_else(|| format!("No spreadsheet called \"{q}\" on the phone"))
    }

    fn open_rel(&mut self, rel: &str) -> Result<(), String> {
        if self.book.as_ref().is_some_and(|o| o.rel == rel) { return Ok(()) }
        let book = Book::open(&self.inside(rel))?;
        self.book = Some(Open { rel: rel.to_string(), book, tab: 0, sel: None, undo: Vec::new(), ver: 0, saved: 0 });
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        self.recent.truncate(20);
        Ok(())
    }

    fn cur(&mut self) -> Result<&mut Open, String> { self.book.as_mut().ok_or_else(|| "No spreadsheet is open. Open one first.".to_string()) }

    fn save_now(&mut self) -> Result<(), String> {
        let root = self.root.clone();
        let o = self.cur()?;
        o.ver += 1;
        o.book.save(&root.join(&o.rel))?;
        o.saved = now_ms();
        Ok(())
    }

    /// The sheet named by `sheet` (a name or 1-based number), else the one showing.
    fn tab_of(o: &Open, a: &Value) -> Result<usize, String> {
        match a.get("sheet") {
            Some(Value::Number(n)) => n.as_u64().filter(|&n| n >= 1 && (n as usize) <= o.book.sheets.len()).map(|n| n as usize - 1).ok_or_else(|| "No such sheet".into()),
            Some(Value::String(s)) if !s.trim().is_empty() => o.book.sheets.iter().position(|x| x.name.eq_ignore_ascii_case(s.trim()))
                .or_else(|| s.trim().parse::<usize>().ok().filter(|&n| n >= 1 && n <= o.book.sheets.len()).map(|n| n - 1))
                .ok_or_else(|| format!("No sheet called {s}")),
            _ => Ok(o.tab),
        }
    }

    fn cell_arg(a: &Value) -> Result<(u32, u32), String> {
        if let Some(c) = arg_str(a, "cell") { return parse_ref(c).ok_or_else(|| format!("'{c}' isn't a cell like B3")) }
        match (arg_u64(a, "col"), arg_u64(a, "row")) { (Some(c), Some(r)) if r >= 1 => Ok((c as u32, r as u32)), _ => Err("Which cell? (like B3)".into()) }
    }

    fn info(&self) -> Value {
        match &self.book {
            Some(o) => {
                let s = &o.book.sheets[o.tab];
                let (c, r) = s.used();
                json!({ "path": o.rel, "name": Path::new(&o.rel).file_name().map(|n| n.to_string_lossy().into_owned()), "sheets": o.book.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "sheet": s.name, "rows": r, "cols": c })
            }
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
        if matches!(method, "set" | "fill" | "read" | "get" | "add_sheet") && (arg_str(a, "path").is_some() || arg_str(a, "query").is_some_and(|q| !q.trim().is_empty())) {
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
            // A new spreadsheet. `csv` (or `text`): rows, commas between cells; cells may be formulas.
            "new" | "create" => {
                let title = arg_str(a, "title").or_else(|| arg_str(a, "name")).map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Untitled").trim_end_matches(".xlsx").to_string();
                let text = arg_str(a, "csv").or_else(|| arg_str(a, "text")).unwrap_or("");
                let sheet = arg_str(a, "sheet").filter(|s| !s.trim().is_empty()).unwrap_or("Sheet1");
                let rows = xlsx::csv_rows(text, if text.contains('\t') && !text.contains(',') { '\t' } else { ',' });
                let mut book = Book::from_rows(sheet, &rows, Format::Xlsx);
                let path = self.unique("Documents", &title, "xlsx");
                book.save(&path)?;
                let rel = self.rel(&path);
                self.book = None;
                self.open_rel(&rel)?;
                if rows.is_empty() { if let Some(o) = self.book.as_mut() { o.sel = Some((0, 1)) } }
                (json!({ "made": rel, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "rows": rows.len() }), true)
            }
            "open" => { let rel = self.find(a)?; self.open_rel(&rel)?; (self.info(), true) }
            "back" | "close" => {
                match self.book.as_mut() { Some(o) if o.sel.is_some() && method == "back" => o.sel = None, _ => self.book = None }
                (json!({}), false)
            }
            "tab" => {
                let o = self.cur()?;
                o.tab = Self::tab_of(o, a)?;
                o.sel = None;
                (json!({}), false)
            }
            "select" => {
                let (c, r) = Self::cell_arg(a)?;
                let o = self.cur()?;
                o.sel = Some((c, r));
                (json!({}), false)
            }
            "set" => {
                let (c, r) = Self::cell_arg(a)?;
                let text = arg_str(a, "text").or_else(|| arg_str(a, "value")).unwrap_or("").to_string();
                let o = self.cur()?;
                let tab = Self::tab_of(o, a)?;
                let before = o.book.clone();
                o.book.set(tab, c, r, &text)?;
                o.undo.push(before);
                if o.undo.len() > 12 { o.undo.remove(0); }
                // The screen's Done moves down a row, like Enter in Excel.
                if a.get("ui") == Some(&json!(true)) && tab == o.tab { o.sel = if arg_str(a, "then") == Some("stay") { Some((c, r)) } else { None } }
                let shown = o.book.shown(tab, c, r);
                self.save_now()?;
                (json!({ "cell": cell_name(c, r), "shows": shown }), false)
            }
            // A block of cells from CSV text, from `cell` (top-left; A1 when left out).
            "fill" => {
                let (c0, r0) = if arg_str(a, "cell").is_some() { Self::cell_arg(a)? } else { (0, 1) };
                let text = arg_str(a, "csv").or_else(|| arg_str(a, "text")).ok_or("missing 'csv'")?.to_string();
                let o = self.cur()?;
                let tab = Self::tab_of(o, a)?;
                let before = o.book.clone();
                let rows = xlsx::csv_rows(&text, if text.contains('\t') && !text.contains(',') { '\t' } else { ',' });
                let mut n = 0;
                for (i, row) in rows.iter().enumerate() {
                    for (j, v) in row.iter().enumerate() {
                        o.book.set(tab, c0 + j as u32, r0 + i as u32, v)?;
                        n += 1;
                    }
                }
                o.undo.push(before);
                if o.undo.len() > 12 { o.undo.remove(0); }
                self.save_now()?;
                (json!({ "cells": n, "from": cell_name(c0, r0) }), false)
            }
            "add_sheet" => {
                let name = arg_str(a, "name").unwrap_or("").to_string();
                let o = self.cur()?;
                if o.book.format != Format::Xlsx { return Err("A CSV file has one sheet. Save it as Excel first.".into()) }
                let before = o.book.clone();
                let i = o.book.add_sheet(&name);
                o.undo.push(before);
                o.tab = i;
                o.sel = None;
                let name = o.book.sheets[i].name.clone();
                self.save_now()?;
                (json!({ "sheet": name }), false)
            }
            "read" | "get" => {
                let o = self.book.as_ref().ok_or("Which spreadsheet?")?;
                let tab = Self::tab_of(o, a)?;
                let grid = o.book.grid(tab);
                let mut text = format!("Sheet \"{}\" ({} of {}: {})\n", o.book.sheets[tab].name, tab + 1, o.book.sheets.len(), o.book.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "));
                for (i, row) in grid.iter().enumerate().take(200) {
                    let cells: Vec<String> = row.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(j, v)| {
                        let input = o.book.input(tab, j as u32, i as u32 + 1);
                        if input.starts_with('=') { format!("{}={} ({input})", cell_name(j as u32, i as u32 + 1), v) } else { format!("{}={v}", cell_name(j as u32, i as u32 + 1)) }
                    }).collect();
                    if !cells.is_empty() { text.push_str(&cells.join(" | ")); text.push('\n'); }
                }
                if grid.len() > 200 { text.push_str(&format!("…and {} more rows\n", grid.len() - 200)) }
                (json!({ "path": o.rel, "text": text, "rows": grid.len() }), true)
            }
            "undo" => {
                let o = self.cur()?;
                let prev = o.undo.pop().ok_or("Nothing to undo")?;
                o.book = prev;
                o.tab = o.tab.min(o.book.sheets.len() - 1);
                o.sel = None;
                self.save_now()?;
                (json!({}), false)
            }
            "save_as_excel" => {
                let o = self.book.as_ref().ok_or("No spreadsheet is open")?;
                if o.book.format == Format::Xlsx { return Ok((json!({ "path": o.rel }), false)) }
                let stem = Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let rows = o.book.grid(0);
                let mut b = Book::from_rows(&stem, &rows, Format::Xlsx);
                let path = self.unique("Documents", &stem, "xlsx");
                b.save(&path)?;
                let rel = self.rel(&path);
                self.book = None;
                self.open_rel(&rel)?;
                (json!({ "path": rel }), true)
            }
            "delete" => {
                let rel = self.find(a)?;
                std::fs::remove_file(self.inside(&rel)).map_err(|e| format!("Couldn't delete: {e}"))?;
                if self.book.as_ref().is_some_and(|o| o.rel == rel) { self.book = None }
                self.recent.retain(|r| r != &rel);
                (json!({ "deleted": rel }), true)
            }
            "import" => {
                let rel = import_picked(&self.root, a, |p| Format::of(p).is_some())?;
                self.book = None;
                self.open_rel(&rel)?;
                (json!({ "open": "sheets", "path": rel }), true)
            }
            "fetch" => {
                let url = arg_str(a, "url").ok_or("missing 'url'")?;
                let name = arg_str(a, "name").map(String::from).unwrap_or_else(|| url.rsplit('/').next().unwrap_or("Sheet.xlsx").split('?').next().unwrap_or("").to_string());
                let name = crate::net::unpercent(&name);
                let p = Path::new(&name);
                if Format::of(p).is_none() { return Err("Sheets opens .xlsx, .csv and .tsv files".into()) }
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let bytes = crate::net::get_bytes(url)?;
                let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Sheet".into());
                let same = self.inside("Documents").join(format!("{}.{ext}", safe_stem(&stem)));
                let path = if std::fs::read(&same).is_ok_and(|b| b == bytes) { same } else { self.unique("Documents", &stem, &ext) };
                if !path.exists() { if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); } std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?; }
                let rel = self.rel(&path);
                self.book = None;
                self.open_rel(&rel)?;
                (json!({ "open": "sheets", "path": rel }), true)
            }
            "ask" => {
                let req = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("Type what you'd like Joy to do")?;
                let o = self.book.as_ref().ok_or("Open a spreadsheet first")?;
                (json!({ "ask": format!("In my spreadsheet \"{}\" (Sheets, path {}, sheet \"{}\"): {req}", Path::new(&o.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), o.rel, o.book.sheets[o.tab].name) }), false)
            }
            m => return Err(format!("Sheets can't '{m}'")),
        })
    }

    pub fn view(&self) -> SheetsView {
        let open = self.book.as_ref().map(|o| {
            let s = &o.book.sheets[o.tab];
            let (uc, ur) = s.used();
            let (sc, sr) = o.sel.map(|(c, r)| (c + 1, r)).unwrap_or((0, 0));
            let ncols = uc.max(sc).max(5).saturating_add(1).min(MAX_COLS);
            let nrows = (ur.max(sr) + 4).max(20).min(MAX_ROWS);
            let rows: Vec<RowView> = (1..=nrows).map(|r| RowView { n: r, cells: (0..ncols).map(|c| {
                let cell = s.get(c, r);
                CellView { t: o.book.shown(o.tab, c, r), num: cell.is_some_and(|x| matches!(x.value, xlsx::Val::Num(_))), f: cell.is_some_and(|x| x.formula.is_some()) }
            }).collect() }).collect();
            let widths: Vec<u32> = (0..ncols as usize).map(|c| rows_w(&rows, c)).collect();
            OpenBook { widths,
                path: o.rel.clone(),
                name: Path::new(&o.rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                format: match o.book.format { Format::Xlsx => "Excel", Format::Csv => "CSV", Format::Tsv => "TSV" }.into(),
                tabs: o.book.sheets.iter().map(|s| s.name.clone()).collect(), tab: o.tab,
                cols: (0..ncols).map(col_name).collect(), rows,
                sel: o.sel.map(|(c, r)| Selected { cell: cell_name(c, r), col: c, row: r, input: o.book.input(o.tab, c, r), shown: o.book.shown(o.tab, c, r), locked: s.get(c, r).is_some_and(|x| x.locked) }),
                can_undo: !o.undo.is_empty(), ver: o.ver,
                saved: if o.saved > 0 { format!("Saved {}", say_when(o.saved)) } else { String::new() },
                more: ur > MAX_ROWS || uc > MAX_COLS,
            }
        });
        let q = self.query.to_lowercase();
        let files = if open.is_some() { vec![] } else {
            self.files().into_iter()
                .filter(|(p, _)| q.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q)))
                .take(50)
                .map(|(p, m)| { let rel = self.rel(&p); FileRow {
                    name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    folder: rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default(),
                    kind: p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(),
                    when: say_when(mtime(&m)), size: human(m.len()), path: rel,
                } }).collect()
        };
        SheetsView { query: self.query.clone(), files, open, error: self.error.clone() }
    }
}

fn rows_w(rows: &[RowView], c: usize) -> u32 {
    rows.iter().filter_map(|r| r.cells.get(c)).map(|x| x.t.chars().count() as u32).max().unwrap_or(0).clamp(5, 12) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets(name: &str) -> (Sheets, PathBuf) {
        let d = std::env::temp_dir().join(format!("pine-sheets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Documents")).unwrap();
        let mut s = Sheets::default();
        s.set_root(d.clone());
        (s, d)
    }

    #[test]
    fn make_edit_undo_reopen() {
        let (mut s, root) = sheets("flow");
        let r = s.handle("new", &json!({ "title": "Budget", "csv": "Item,Cost\nRent,1200\nFood,300\nTotal,=SUM(B2:B3)" })).unwrap().0;
        assert_eq!(r["made"], "Documents/Budget.xlsx");
        let v = s.view().open.unwrap();
        assert_eq!(v.rows[3].cells[1].t, "1500");
        assert!(v.rows[3].cells[1].f && v.rows[1].cells[1].num);
        s.handle("select", &json!({ "cell": "B2" })).unwrap();
        assert_eq!(s.view().open.unwrap().sel.unwrap().input, "1200");
        s.handle("set", &json!({ "cell": "B2", "text": "1250", "ui": true })).unwrap();
        assert_eq!(s.view().open.unwrap().rows[3].cells[1].t, "1550");
        s.handle("undo", &json!({})).unwrap();
        assert_eq!(s.view().open.unwrap().rows[3].cells[1].t, "1500");
        s.handle("set", &json!({ "cell": "C1", "text": "Paid?" })).unwrap();
        let b = Book::open(&root.join("Documents/Budget.xlsx")).unwrap();
        assert_eq!(b.shown(0, 2, 1), "Paid?", "saved to the file at once");
        s.handle("add_sheet", &json!({ "name": "March" })).unwrap();
        s.handle("fill", &json!({ "cell": "B2", "csv": "1,2\n3,=B2+C2" })).unwrap();
        let r = s.handle("read", &json!({ "query": "budget", "sheet": "March" })).unwrap().0;
        assert!(r["text"].as_str().unwrap().contains("C3=3 (=B2+C2)"), "{}", r["text"]);
        s.handle("back", &json!({})).unwrap();
        assert_eq!(s.view().files[0].name, "Budget");
    }

    #[test]
    fn csv_files_and_errors() {
        let (mut s, root) = sheets("csv");
        std::fs::write(root.join("Documents/list.csv"), "name,qty\napples,3\n").unwrap();
        s.handle("open", &json!({ "query": "list" })).unwrap();
        s.handle("set", &json!({ "cell": "B3", "text": "7" })).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("Documents/list.csv")).unwrap(), "name,qty\r\napples,3\r\n,7\r\n");
        assert!(s.handle("set", &json!({ "cell": "ZZZZ1", "text": "x" })).is_err());
        s.handle("save_as_excel", &json!({})).unwrap();
        assert!(root.join("Documents/list.xlsx").is_file());
        assert!(s.handle("open", &json!({ "path": "../../etc/passwd" })).is_err());
    }
}
