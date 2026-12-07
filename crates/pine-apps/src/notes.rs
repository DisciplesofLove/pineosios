//! Notes: quick notes with titles, pinning and search.
use crate::{arg_str, arg_u64, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NoteItem { pub id: u64, pub title: String, pub body: String, #[serde(default)] pub pinned: bool, pub updated: i64 }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Notes {
    pub items: Vec<NoteItem>,
    next: u64,
    /// The note open in the editor (0 = a new one).
    #[serde(skip)]
    open: Option<u64>,
    #[serde(skip)]
    query: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NoteRow { pub id: u64, pub title: String, pub snippet: String, pub when: String, pub pinned: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NoteEdit { pub id: u64, pub title: String, pub body: String, pub pinned: bool, pub when: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NotesView { pub query: String, pub total: usize, pub list: Vec<NoteRow>, pub editing: Option<NoteEdit> }

fn title_from(body: &str) -> String {
    let first = body.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Untitled");
    if first.chars().count() > 40 { format!("{}…", first.chars().take(40).collect::<String>().trim_end()) } else { first.to_string() }
}

impl Notes {
    fn matching(&self, q: &str) -> Vec<&NoteItem> {
        let q = q.trim().to_lowercase();
        let mut v: Vec<&NoteItem> = self.items.iter()
            .filter(|n| q.is_empty() || n.title.to_lowercase().contains(&q) || n.body.to_lowercase().contains(&q))
            .collect();
        v.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated.cmp(&a.updated)));
        v
    }

    pub fn inner(&self) -> bool { self.open.is_some() }

    /// Returns (result, changed-on-disk).
    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "add" | "save" => {
                let body = arg_str(a, "body").or_else(|| arg_str(a, "text")).unwrap_or("").trim().to_string();
                let title = arg_str(a, "title").map(str::trim).filter(|t| !t.is_empty()).map(String::from);
                let id = arg_u64(a, "id").unwrap_or(0);
                if body.is_empty() && title.is_none() {
                    if method == "save" { self.open = None; return Ok((json!({ "saved": false }), false)) }
                    return Err("The note is empty".into());
                }
                let title = title.unwrap_or_else(|| title_from(&body));
                if let Some(n) = self.items.iter_mut().find(|n| n.id == id && id != 0) {
                    n.title = title; n.body = body; n.updated = now_ms();
                    let r = json!(n);
                    self.open = None;
                    (r, true)
                } else {
                    self.next += 1;
                    let n = NoteItem { id: self.next, title, body, pinned: false, updated: now_ms() };
                    let r = json!(n);
                    self.items.push(n);
                    if method == "save" { self.open = None }
                    (r, true)
                }
            }
            "append" => {
                // Adding to a list that doesn't exist yet makes it.
                let id = match self.find_one(a) {
                    Ok(id) => id,
                    Err(_) => {
                        let title = arg_str(a, "query").or_else(|| arg_str(a, "title")).ok_or("Which note?")?.trim().to_string();
                        self.next += 1;
                        self.items.push(NoteItem { id: self.next, title, body: String::new(), pinned: false, updated: now_ms() });
                        self.next
                    }
                };
                let text = arg_str(a, "text").or_else(|| arg_str(a, "body")).ok_or("missing 'text'")?;
                let n = self.items.iter_mut().find(|n| n.id == id).unwrap();
                if !n.body.is_empty() { n.body.push('\n') }
                n.body.push_str(text.trim());
                n.updated = now_ms();
                (json!(n), true)
            }
            "delete" => {
                let id = match arg_u64(a, "id") { Some(id) => id, None => self.find_one(a)? };
                let Some(i) = self.items.iter().position(|n| n.id == id) else { return Err("No such note".into()) };
                let n = self.items.remove(i);
                if self.open == Some(id) { self.open = None }
                (json!({ "deleted": n.title }), true)
            }
            "pin" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let n = self.items.iter_mut().find(|n| n.id == id).ok_or("No such note")?;
                n.pinned = !n.pinned;
                (json!({ "pinned": n.pinned }), true)
            }
            "list" | "search" | "find" => {
                let q = arg_str(a, "query").unwrap_or("");
                if method == "find" { self.query = q.to_string() }
                let v: Vec<Value> = self.matching(q).into_iter().take(20).map(|n| json!({ "id": n.id, "title": n.title, "body": n.body, "pinned": n.pinned })).collect();
                (json!(v), false)
            }
            "get" => {
                let id = match arg_u64(a, "id") { Some(id) => id, None => self.find_one(a)? };
                (json!(self.items.iter().find(|n| n.id == id).ok_or("No such note")?), false)
            }
            "open" => { self.open = Some(arg_u64(a, "id").ok_or("missing 'id'")?); (json!({}), false) }
            "new" => { self.open = Some(0); (json!({}), false) }
            "back" => { self.open = None; (json!({}), false) }
            m => return Err(format!("Notes can't '{m}'")),
        })
    }

    /// A note named by id, or the best match for `query`/`title`.
    fn find_one(&self, a: &Value) -> Result<u64, String> {
        if let Some(id) = arg_u64(a, "id") { return Ok(id) }
        let q = arg_str(a, "query").or_else(|| arg_str(a, "title")).ok_or("Which note?")?;
        let q = q.to_lowercase();
        self.items.iter().find(|n| n.title.to_lowercase() == q)
            .or_else(|| self.matching(&q).into_iter().next())
            .map(|n| n.id).ok_or_else(|| format!("No note matches '{q}'"))
    }

    pub fn view(&self) -> NotesView {
        let list = self.matching(&self.query).into_iter().map(|n| NoteRow {
            id: n.id, title: n.title.clone(), pinned: n.pinned, when: say_when(n.updated),
            snippet: n.body.lines().filter(|l| l.trim() != n.title).collect::<Vec<_>>().join(" ").chars().take(90).collect(),
        }).collect();
        let editing = self.open.map(|id| match self.items.iter().find(|n| n.id == id) {
            Some(n) => NoteEdit { id, title: n.title.clone(), body: n.body.clone(), pinned: n.pinned, when: say_when(n.updated) },
            None => NoteEdit::default(),
        });
        NotesView { query: self.query.clone(), total: self.items.len(), list, editing }
    }
}
