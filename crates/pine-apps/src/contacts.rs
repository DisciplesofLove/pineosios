//! Contacts: names, numbers and emails. Joy uses them to resolve "call Mom".
use crate::{arg_str, arg_u64};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Contact {
    pub id: u64,
    pub name: String,
    #[serde(default)] pub phone: String,
    #[serde(default)] pub email: String,
    #[serde(default)] pub favorite: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Contacts {
    pub items: Vec<Contact>,
    next: u64,
    #[serde(skip)] open: Option<u64>,
    #[serde(skip)] editing: bool,
    #[serde(skip)] query: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContactRow { pub id: u64, pub name: String, pub phone: String, pub initials: String, pub hue: u16, pub favorite: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContactsView {
    pub query: String,
    pub total: usize,
    pub list: Vec<ContactRow>,
    /// The contact being looked at (id 0 = a new one).
    pub open: Option<ContactRow>,
    pub email: String,
    pub editing: bool,
}

pub fn initials(name: &str) -> String {
    let mut w = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    let a = w.next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let b = w.last().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    a + &b
}

/// A stable color per name for the avatar.
pub fn hue(name: &str) -> u16 { (name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360) as u16 }

fn row(c: &Contact) -> ContactRow {
    ContactRow { id: c.id, name: c.name.clone(), phone: c.phone.clone(), initials: initials(&c.name), hue: hue(&c.name), favorite: c.favorite }
}

/// Looks like something you can dial.
pub fn is_number(s: &str) -> bool {
    let d = s.chars().filter(char::is_ascii_digit).count();
    d >= 3 && s.chars().all(|c| c.is_ascii_digit() || " +-().#*".contains(c))
}

impl Contacts {
    fn sorted(&self, q: &str) -> Vec<&Contact> {
        let q = q.trim().to_lowercase();
        let qd: String = q.chars().filter(char::is_ascii_digit).collect();
        let mut v: Vec<&Contact> = self.items.iter().filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q)
            || (!qd.is_empty() && c.phone.chars().filter(char::is_ascii_digit).collect::<String>().contains(&qd))).collect();
        v.sort_by(|a, b| b.favorite.cmp(&a.favorite).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        v
    }

    /// The best contact for a name ("mom", "Sam's", "sam lee").
    pub fn lookup(&self, who: &str) -> Option<&Contact> {
        let w = who.trim().trim_end_matches("'s").trim_end_matches("’s").to_lowercase();
        let w = w.strip_prefix("my ").unwrap_or(&w);
        if w.is_empty() { return None }
        self.items.iter().find(|c| c.name.to_lowercase() == w)
            .or_else(|| self.items.iter().find(|c| c.name.to_lowercase().split_whitespace().next() == Some(w)))
            .or_else(|| self.items.iter().find(|c| c.name.to_lowercase().starts_with(w)))
            .or_else(|| self.items.iter().find(|c| c.name.to_lowercase().contains(w)))
    }

    pub fn inner(&self) -> bool { self.open.is_some() }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "add" | "save" => {
                let name = arg_str(a, "name").map(str::trim).unwrap_or("").to_string();
                let phone = arg_str(a, "phone").or_else(|| arg_str(a, "number")).unwrap_or("").trim().to_string();
                let email = arg_str(a, "email").unwrap_or("").trim().to_string();
                if name.is_empty() { return Err("A contact needs a name".into()) }
                if !phone.is_empty() && !is_number(&phone) { return Err(format!("'{phone}' doesn't look like a phone number")) }
                let id = arg_u64(a, "id").unwrap_or(0);
                let c = if let Some(c) = self.items.iter_mut().find(|c| c.id == id && id != 0) {
                    c.name = name; c.phone = phone; c.email = email;
                    c.clone()
                } else {
                    if let Some(c) = self.items.iter().find(|c| c.name.eq_ignore_ascii_case(&name) && method == "add") {
                        if phone.is_empty() || c.phone == phone { return Ok((json!(c), false)) }
                    }
                    self.next += 1;
                    let c = Contact { id: self.next, name, phone, email, favorite: false };
                    self.items.push(c.clone());
                    c
                };
                if method == "save" { self.open = Some(c.id); self.editing = false }
                (json!(c), true)
            }
            "delete" => {
                let id = match arg_u64(a, "id") { Some(id) => id, None => self.lookup(arg_str(a, "name").ok_or("Which contact?")?).ok_or("No such contact")?.id };
                let i = self.items.iter().position(|c| c.id == id).ok_or("No such contact")?;
                let c = self.items.remove(i);
                self.open = None; self.editing = false;
                (json!({ "deleted": c.name }), true)
            }
            "favorite" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let c = self.items.iter_mut().find(|c| c.id == id).ok_or("No such contact")?;
                c.favorite = !c.favorite;
                (json!({ "favorite": c.favorite }), true)
            }
            "find" | "lookup" => {
                let q = arg_str(a, "query").or_else(|| arg_str(a, "name")).unwrap_or("");
                if method == "find" && a.get("ui").is_some() { self.query = q.to_string(); return Ok((json!({}), false)) }
                let mut hits: Vec<&Contact> = self.lookup(q).into_iter().collect();
                for c in self.sorted(q) { if !hits.iter().any(|h| h.id == c.id) { hits.push(c) } }
                (json!(hits.into_iter().take(10).collect::<Vec<_>>()), false)
            }
            "list" => (json!(self.sorted("")), false),
            "open" => { self.open = Some(arg_u64(a, "id").ok_or("missing 'id'")?); self.editing = false; (json!({}), false) }
            "new" => { self.open = Some(0); self.editing = true; (json!({}), false) }
            "edit" => { self.editing = true; (json!({}), false) }
            "back" => {
                if self.editing && self.open != Some(0) { self.editing = false } else { self.open = None; self.editing = false }
                (json!({}), false)
            }
            m => return Err(format!("Contacts can't '{m}'")),
        })
    }

    pub fn view(&self) -> ContactsView {
        let open = self.open.map(|id| self.items.iter().find(|c| c.id == id).map(row).unwrap_or_default());
        let email = self.open.and_then(|id| self.items.iter().find(|c| c.id == id)).map(|c| c.email.clone()).unwrap_or_default();
        ContactsView { query: self.query.clone(), total: self.items.len(), list: self.sorted(&self.query).into_iter().map(row).collect(), open, email, editing: self.editing }
    }
}
