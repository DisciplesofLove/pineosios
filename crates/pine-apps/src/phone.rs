//! The Phone screen: recent calls, the people in Contacts, and the keypad.
//! Calls come from the call log (`log`), which on Android is copied from the
//! phone's own; people come from `contacts`. Tapping either one calls.
use crate::{arg_str, contacts::{hue, initials, is_number, ContactRow}, log::{number_key, Entry}, say_when, Apps};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Rows of recent calls shown (each may be several calls in a row with one person).
const RECENTS: usize = 100;

/// Which tab is open and what is typed in the search box. Not kept.
#[derive(Debug, Default)]
pub struct Phone { tab: String, query: String }

/// One line of Recents: a call, or a few in a row with the same person.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CallRow {
    pub name: String,
    /// Empty when there is nobody to call back (a hidden number).
    pub number: String,
    /// in, out or missed.
    pub direction: String,
    pub count: usize,
    pub when: String,
    /// "4 min", or empty.
    pub length: String,
    pub initials: String,
    pub hue: u16,
}

/// The call going on now, for the call screen and the bar the rest of Joy shows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CallView {
    /// dialing, ringing or active.
    pub state: String,
    pub incoming: bool,
    /// The name, else the number, else empty (the phone doesn't say).
    pub who: String,
    /// The number, when `who` is a name.
    pub number: String,
    pub initials: String,
    pub hue: u16,
    /// When it was answered (ms); 0: not known.
    pub since: i64,
    /// The phone has a call screen of its own to go to (mute, speaker, keypad).
    pub can_show: bool,
}

/// Someone the keypad can find by number or by the letters on the keys.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Dialable { pub name: String, pub number: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PhoneView {
    #[serde(default)] pub call: Option<CallView>,
    /// The keypad: who it can find, and the number dialled last (Call with nothing typed brings it back).
    #[serde(default)] pub dialable: Vec<Dialable>,
    #[serde(default)] pub last: String,
    /// idle, or what the call is doing.
    pub call_state: String,
    /// recents, contacts or keypad.
    pub tab: String,
    pub recents: Vec<CallRow>,
    pub people: Vec<ContactRow>,
    /// Everyone in Contacts, whatever is typed in the search box.
    pub total: usize,
    pub query: String,
    /// Why the phone's own calls can't be shown, in plain words.
    pub trouble: String,
    /// The phone's Settings has a switch that may bring calls or contacts in.
    pub can_allow: bool,
    /// Joy could be this phone's phone app and isn't, and the owner hasn't said "Not now".
    #[serde(default)] pub offer_app: bool,
}

fn length(secs: u64) -> String {
    match secs {
        0 => String::new(),
        1..=59 => format!("{secs} sec"),
        60..=3599 => format!("{} min", secs / 60),
        _ => format!("{} hr {} min", secs / 3600, secs % 3600 / 60),
    }
}

fn recents(calls: &[Entry], people: &[crate::contacts::Contact]) -> Vec<CallRow> {
    let names: HashMap<String, &str> = people.iter().filter(|c| !c.phone.trim().is_empty()).map(|c| (number_key(&c.phone), c.name.as_str())).collect();
    let mut newest: Vec<&Entry> = calls.iter().filter(|e| e.kind == "call").collect();
    newest.sort_by_key(|e| std::cmp::Reverse(e.at));
    let mut out: Vec<CallRow> = Vec::new();
    let mut last = (String::new(), false);
    for e in newest {
        let this = (number_key(&e.number), e.direction == "missed");
        if let Some(row) = out.last_mut().filter(|_| this == last) { row.count += 1; continue }
        if out.len() == RECENTS { break }
        // The name in Contacts now, else the one the call came with.
        let name = names.get(&this.0).map_or(e.name.trim(), |n| n).to_string();
        // Hidden callers come as nothing, or as -1 and -2 on some phones.
        let known = is_number(&e.number) && !e.number.starts_with('-');
        let shown = if !name.is_empty() { name } else if known { String::new() } else { "Private number".into() };
        out.push(CallRow {
            initials: if shown.is_empty() || !known { "#".into() } else { initials(&shown) },
            hue: hue(if shown.is_empty() { &e.number } else { &shown }),
            name: shown, number: if known { e.number.clone() } else { String::new() },
            direction: e.direction.clone(), count: 1,
            when: if e.live { "Now".into() } else { say_when(e.at) }, length: length(e.secs),
        });
        last = this;
    }
    out
}

impl Phone {
    /// `tab` and `find`, the parts that only change what is on the screen.
    pub fn handle(&mut self, method: &str, a: &Value) -> Result<Value, String> {
        match method {
            "tab" => {
                let tab = arg_str(a, "tab").unwrap_or("");
                if !["recents", "contacts", "keypad"].contains(&tab) { return Err(format!("Phone has no '{tab}' tab")) }
                self.tab = tab.into();
                self.query.clear();
            }
            "find" => self.query = arg_str(a, "query").unwrap_or("").into(),
            m => return Err(format!("Phone can't '{m}'")),
        }
        Ok(json!({}))
    }
}

impl Apps {
    /// Who a call is with, by name when Contacts has the number. None: no call.
    pub fn call_view(&self, c: &pine_hal::CallNow, can_show: bool) -> Option<CallView> {
        let state = match c.state { pine_hal::CallState::Idle => return None, pine_hal::CallState::Dialing => "dialing", pine_hal::CallState::Ringing => "ringing", pine_hal::CallState::Active => "active" };
        let number = if is_number(&c.number) && !c.number.starts_with('-') { c.number.clone() } else { String::new() };
        let name = if number.is_empty() { String::new() } else { self.name_for(&number) };
        let who = if name.is_empty() { number.clone() } else { name.clone() };
        Some(CallView {
            state: state.into(), incoming: c.incoming, initials: if name.is_empty() { "#".into() } else { initials(&name) }, hue: hue(&who),
            number: if name.is_empty() { String::new() } else { number }, who, since: c.since, can_show,
        })
    }

    /// The Phone screen. `fresh`: it was just opened, so it starts at the first tab with
    /// something in it: calls, then people, then the keypad.
    pub fn phone_view(&mut self, call: Option<CallView>, trouble: &str, can_allow: bool, fresh: bool) -> PhoneView {
        if fresh || self.phone.tab.is_empty() {
            self.phone.query.clear();
            self.phone.tab = if self.log.items.iter().any(|e| e.kind == "call") { "recents" } else if !self.contacts.items.is_empty() { "contacts" } else if !trouble.is_empty() { "recents" } else { "keypad" }.into();
        }
        let tab = self.phone.tab.clone();
        PhoneView {
            call_state: call.as_ref().map_or("idle".into(), |c| c.state.clone()), call,
            dialable: if tab == "keypad" { self.contacts.with_numbers("").into_iter().map(|c| Dialable { name: c.name.clone(), number: c.phone.clone() }).collect() } else { vec![] },
            last: self.log.items.iter().rev().find(|e| e.kind == "call" && e.direction == "out" && !e.number.is_empty()).map(|e| e.number.clone()).unwrap_or_default(),
            recents: if tab == "recents" { recents(&self.log.items, &self.contacts.items) } else { vec![] },
            people: if tab == "contacts" { self.contacts.rows(&self.phone.query) } else { vec![] },
            total: self.contacts.items.len(), query: self.phone.query.clone(), trouble: trouble.into(), can_allow, tab, offer_app: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::Contact;

    fn call(number: &str, name: &str, direction: &str, at: i64, secs: u64) -> Entry {
        Entry { id: format!("c{at}"), kind: "call".into(), number: number.into(), name: name.into(), direction: direction.into(), at, secs, ..Default::default() }
    }

    #[test]
    fn recent_calls_are_newest_first_with_names_and_runs_joined() {
        let mom = Contact { id: 1, name: "Mom".into(), phone: "(555) 010-0001".into(), ..Default::default() };
        let log = [
            call("+15550100001", "", "in", 1_000, 240),
            call("+15550100009", "Old Name", "out", 2_000, 0),
            call("+15550100001", "", "missed", 3_000, 0),
            call("5550100001", "Mother", "missed", 4_000, 0),
            Entry { kind: "sms".into(), number: "+15550100002".into(), at: 5_000, ..Default::default() },
            call("", "", "in", 6_000, 3_700),
            call("-2", "", "missed", 7_000, 0),
        ];
        let r = recents(&log, &[mom]);
        let said: Vec<_> = r.iter().map(|c| (c.name.as_str(), c.number.as_str(), c.direction.as_str(), c.count)).collect();
        assert_eq!(said, [
            ("Private number", "", "missed", 1), ("Private number", "", "in", 1),
            ("Mom", "5550100001", "missed", 2), ("Old Name", "+15550100009", "out", 1), ("Mom", "+15550100001", "in", 1),
        ]);
        assert_eq!((r[1].length.as_str(), r[4].length.as_str(), r[3].length.as_str()), ("1 hr 1 min", "4 min", ""));
    }
}
