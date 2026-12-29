//! Calls and texts, both ways, and call transcripts: the phone's own record,
//! which the phone link sends to JoyCreate (where calls and texts with CRM
//! contacts land on their timeline). The system service adds to it as
//! calls are made and texts come and go; `log.add` lets the Android/iOS app
//! hand over the OS's call log, and `log.transcript` keeps what was said on
//! a call (from a recorder or the person's own notes).
use crate::{arg_str, arg_u64, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX: usize = 5000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    /// sms, call or transcript.
    pub kind: String,
    /// in, out or missed.
    #[serde(default)] pub direction: String,
    #[serde(default)] pub number: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub body: String,
    /// Milliseconds since 1970.
    pub at: i64,
    #[serde(default)] pub secs: u64,
    /// For a transcript: the call it belongs to.
    #[serde(default)] pub call: String,
    #[serde(default)] pub summary: String,
    /// A call still going on (or ringing): not shared until it ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub live: bool,
    /// A text the phone's own store has too: its id there.
    #[serde(default, skip_serializing_if = "String::is_empty")] pub os: String,
    /// A group text: everyone else in it (or the group's own address, with an @, for
    /// a Google Messages group chat), and what to call the group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub group: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")] pub title: String,
    /// A text not read yet, here or in the phone's texting app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub unread: bool,
    /// Read here. The phone's texting app can't be told, so it may go on saying unread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub seen: bool,
    /// Pictures and other files in a text; the phone's own store has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub media: Vec<pine_hal::TextFile>,
}

pub use pine_hal::TextFile;

/// The words of a text without the "[Picture]" lines that stand for files shown beside them.
pub fn words_only(body: &str) -> String {
    body.lines().filter(|l| !PLACES.contains(&l.trim())).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// What stands in a text's words for a file (PhoneTexts.kt).
pub const PLACES: [&str; 5] = ["[Picture]", "[Video]", "[Audio]", "[Contact card]", "[Attachment]"];

/// The same person however the number is written: its last ten digits. A
/// name or address a business writes from is itself.
pub fn number_key(n: &str) -> String {
    if n.chars().any(char::is_alphabetic) { return n.trim().to_lowercase() }
    let d: String = n.chars().filter(char::is_ascii_digit).collect();
    if d.len() > 10 { d[d.len() - 10..].to_string() } else if d.is_empty() { n.to_string() } else { d }
}

/// Which of the phone's lists a text came from: `sms-12` is number 12 in `sms`.
fn list_of(os: &str) -> &str { os.split_once('-').map_or(os, |(l, _)| l) }

impl Entry {
    /// Which conversation a text is in: the number's key, or a group's people.
    pub fn thread(&self) -> String {
        if self.group.is_empty() { return number_key(&self.number) }
        let mut k: Vec<String> = self.group.iter().map(|n| number_key(n)).collect();
        k.sort();
        k.dedup();
        k.join(",")
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Log {
    pub items: Vec<Entry>,
    next: u64,
    /// How far the phone's own call log has been copied in: its newest call seen (0: not yet).
    #[serde(default)] pub calls_to: i64,
    /// Texts were looked at since Joy started keeping their pictures. Until then the next look
    /// goes over all of them again, so pictures in older texts show too.
    #[serde(default)] pub media_known: bool,
}

impl Log {
    /// Adds an entry (or nothing, when one with the same id is there). Returns its id.
    pub fn push(&mut self, mut e: Entry) -> String {
        if e.at == 0 { e.at = now_ms() }
        if e.id.is_empty() { self.next += 1; e.id = format!("{}-{}", e.at, self.next) }
        if self.items.iter().any(|x| x.id == e.id) { return e.id }
        let id = e.id.clone();
        self.items.push(e);
        if self.items.len() > MAX { let cut = self.items.len() - MAX; self.items.drain(..cut); }
        id
    }

    /// Brings in calls from the phone's own call log, kept once and in time order. Returns the new ones.
    pub fn sync_calls(&mut self, calls: Vec<Entry>) -> Vec<Entry> {
        self.calls_to = calls.iter().map(|c| c.at).max().unwrap_or(0).max(self.calls_to);
        let known: std::collections::HashSet<&str> = self.items.iter().map(|e| e.id.as_str()).collect();
        let new: Vec<Entry> = calls.into_iter().filter(|c| !c.id.is_empty() && !known.contains(c.id.as_str())).collect();
        // A call dialled from Joy and noted here is the same call; the phone's own entry is the full one.
        self.items.retain(|e| e.kind != "call" || e.id.starts_with("android-") || !new.iter().any(|c| c.direction == e.direction && number_key(&c.number) == number_key(&e.number) && (c.at - e.at).abs() < 120_000));
        self.items.extend(new.iter().cloned());
        self.items.sort_by_key(|e| e.at);
        if self.items.len() > MAX { let cut = self.items.len() - MAX; self.items.drain(..cut); }
        new
    }

    /// A text that arrived, kept once even if the modem shows it again.
    pub fn received_sms(&mut self, from: &str, body: &str, name: &str) -> bool {
        let id = format!("in-{:x}", hash(&format!("{from}\u{1}{body}")));
        if self.items.iter().any(|x| x.id == id) { return false }
        self.push(Entry { id, kind: "sms".into(), direction: "in".into(), number: from.into(), name: name.into(), body: body.into(), ..Default::default() });
        true
    }

    /// When the newest text known to the phone's own store was sent (0: none yet).
    pub fn newest_text(&self) -> i64 { if !self.media_known { return 0 } self.items.iter().filter(|e| !e.os.is_empty()).map(|e| e.at).max().unwrap_or(0) }

    /// Brings in the phone's own texts. One that's here already (sent from
    /// Joy, or kept before Joy read the whole store) is matched, not added
    /// twice, and gets its real time. True when anything changed.
    pub fn sync_texts(&mut self, mut texts: Vec<pine_hal::Text>) -> bool {
        use std::collections::HashMap;
        texts.sort_by_key(|t| t.at);
        let mut changed = !std::mem::replace(&mut self.media_known, true);
        let mut known: HashMap<String, usize> = HashMap::new();
        // Texts the store hasn't been matched with, by conversation and words.
        let mut loose: HashMap<(String, String, bool), Vec<usize>> = HashMap::new();
        // The same ones when they are matched: which list each came from, and when.
        let mut kept: HashMap<(String, String, bool), Vec<(String, i64)>> = HashMap::new();
        for (i, e) in self.items.iter().enumerate().filter(|(_, e)| e.kind == "sms") {
            let words = (e.thread(), e.body.trim().into(), e.direction == "out");
            if e.os.is_empty() { loose.entry(words).or_default().push(i) }
            else { known.insert(e.os.clone(), i); kept.entry(words).or_default().push((list_of(&e.os).into(), e.at)); }
        }
        for t in texts {
            if let Some(e) = known.get(&t.id).map(|i| &mut self.items[*i]) {
                // The same id with another time and other words: the store started over (a new phone).
                if e.at == t.at || e.body == t.body {
                    let unread = t.unread && !t.out && !e.seen;
                    if e.unread != unread || e.body != t.body || e.media != t.media { e.unread = unread; e.body = t.body; e.media = t.media; changed = true }
                    continue;
                }
            }
            let new = Entry {
                id: format!("{}-{}", t.id, t.at), kind: "sms".into(), direction: if t.out { "out" } else { "in" }.into(),
                number: t.number, body: t.body, at: t.at, group: t.group, unread: t.unread && !t.out, os: t.id, media: t.media, ..Default::default()
            };
            // Changing texting apps copies chats from Samsung's list to Android's: one message, two lists.
            let same = kept.entry((new.thread(), new.body.trim().into(), t.out)).or_default();
            if same.iter().any(|(list, at)| list != list_of(&new.os) && (at - t.at).abs() < 2_000) { continue }
            same.push((list_of(&new.os).into(), t.at));
            changed = true;
            let near = |e: &Entry| if t.out { (e.at - t.at).abs() < 600_000 } else { t.at <= e.at + 60_000 };
            let list = loose.get_mut(&(new.thread(), new.body.trim().into(), t.out));
            if let Some(i) = list.and_then(|l| l.iter().position(|i| near(&self.items[*i])).map(|p| l.remove(p))) {
                let e = &mut self.items[i];
                (e.os, e.at, e.unread, e.media) = (new.os, new.at, new.unread, new.media);
                known.insert(e.os.clone(), i);
                continue;
            }
            if self.items.iter().any(|e| e.id == new.id) { continue }
            known.insert(new.os.clone(), self.items.len());
            self.items.push(new);
        }
        if changed {
            self.items.sort_by_key(|e| e.at);
            if self.items.len() > MAX { let cut = self.items.len() - MAX; self.items.drain(..cut); }
        }
        changed
    }

    /// The owner has a text conversation open: its texts are read.
    pub fn read_texts(&mut self, thread: &str) -> bool {
        let mut changed = false;
        for e in self.items.iter_mut().filter(|e| e.unread && e.thread() == thread) { e.unread = false; e.seen = true; changed = true }
        changed
    }

    /// Changes one entry in place. False when there is no such entry.
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Entry)) -> bool {
        match self.items.iter_mut().find(|x| x.id == id) { Some(e) => { f(e); true } None => false }
    }

    /// A call this phone dialled in the last minute that hasn't been matched yet.
    pub fn recent_out(&self, number: &str) -> Option<String> {
        let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
        let n = digits(number);
        self.items.iter().rev().take(20).find(|e| e.kind == "call" && e.direction == "out" && e.secs == 0 && now_ms() - e.at < 60_000 && (n.is_empty() || digits(&e.number).ends_with(&n[n.len().saturating_sub(7)..]))).map(|e| e.id.clone())
    }

    /// The last call still without a length gets one (when it's hung up).
    pub fn call_ended(&mut self) {
        if let Some(c) = self.items.iter_mut().rev().find(|x| x.kind == "call" && x.secs == 0 && x.direction != "missed") {
            c.secs = ((now_ms() - c.at).max(0) / 1000) as u64;
            c.live = false;
        }
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "list" => {
                let kind = arg_str(a, "kind").unwrap_or("");
                let limit = arg_u64(a, "limit").unwrap_or(500) as usize;
                let finished = a.get("finished").and_then(Value::as_bool).unwrap_or(false);
                let q: String = arg_str(a, "number").unwrap_or("").chars().filter(char::is_ascii_digit).collect();
                let v: Vec<&Entry> = self.items.iter().rev()
                    .filter(|e| kind.is_empty() || e.kind == kind)
                    .filter(|e| !(finished && e.live))
                    .filter(|e| q.is_empty() || e.number.chars().filter(char::is_ascii_digit).collect::<String>().ends_with(&q))
                    .take(limit).collect();
                (json!(v), false)
            }
            "add" => {
                let kind = arg_str(a, "kind").unwrap_or("call");
                if !matches!(kind, "sms" | "call" | "transcript") { return Err("kind is sms, call or transcript".into()) }
                let e = Entry {
                    id: arg_str(a, "id").unwrap_or("").into(), kind: kind.into(), direction: arg_str(a, "direction").unwrap_or("in").into(),
                    number: arg_str(a, "number").unwrap_or("").into(), name: arg_str(a, "name").unwrap_or("").into(), body: arg_str(a, "body").or_else(|| arg_str(a, "text")).unwrap_or("").into(),
                    at: a.get("at").and_then(Value::as_i64).unwrap_or(0), secs: arg_u64(a, "secs").unwrap_or(0), call: arg_str(a, "call").unwrap_or("").into(), summary: arg_str(a, "summary").unwrap_or("").into(), ..Default::default()
                };
                (json!({ "id": self.push(e) }), true)
            }
            "transcript" => {
                let text = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("What was said on the call?")?;
                // Without a number: the most recent call.
                let last = self.items.iter().rev().find(|e| e.kind == "call").cloned();
                let number = arg_str(a, "number").map(String::from).or_else(|| last.as_ref().map(|c| c.number.clone())).unwrap_or_default();
                let call = arg_str(a, "call").map(String::from).or_else(|| last.as_ref().filter(|c| c.number == number).map(|c| c.id.clone())).unwrap_or_default();
                let id = self.push(Entry { kind: "transcript".into(), number, body: text.into(), call, summary: arg_str(a, "summary").unwrap_or("").into(), ..Default::default() });
                (json!({ "id": id }), true)
            }
            m => return Err(format!("The call log can't '{m}'")),
        })
    }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pine_hal::Text;

    fn t(id: &str, number: &str, body: &str, at: i64, out: bool) -> Text { Text { id: id.into(), number: number.into(), body: body.into(), at, out, unread: !out, ..Default::default() } }

    #[test]
    fn a_chat_copied_to_another_texting_app_shows_once() {
        let mut l = Log::default();
        l.sync_texts(vec![t("im-1", "+15550100001", "ok", 10_400, false), t("im-2", "+15550100001", "ok", 11_000, false)]);
        assert_eq!(l.items.len(), 2, "two the same from one list are two texts");
        let moved = vec![t("mms-7", "+15550100001", "ok", 10_000, false), t("mms-8", "+15550100001", "ok", 11_000, false), t("mms-9", "+15550100001", "bye", 20_000, false)];
        assert!(l.sync_texts(moved.clone()));
        assert_eq!(l.items.len(), 3, "only the new one is added");
        assert!(!l.sync_texts(moved), "and looking again changes nothing");
    }

    #[test]
    fn the_phones_texts_come_in_once_with_their_real_times() {
        let mut l = Log::default();
        // Kept by an older Joy: newest first, all stamped when it first looked.
        l.received_sms("+15550100001", "ok", "Mom");
        let looked = l.items[0].at;
        // Sent from Joy; the phone's store gets a copy a moment later.
        l.push(Entry { kind: "sms".into(), direction: "out".into(), number: "5550100001".into(), body: "On my way".into(), at: looked + 5_000, ..Default::default() });
        let ids: Vec<String> = l.items.iter().map(|e| e.id.clone()).collect();
        let store = vec![t("sms-3", "+1 555 010 0001", "On my way", looked + 5_400, true), t("mms-1", "+15550100001", "Are you coming?", looked - 60_000, false),
            t("sms-1", "+15550100001", "ok", looked - 90_000, false), t("sms-2", "+15550100001", "ok", looked - 30_000, false)];
        assert!(l.sync_texts(store.clone()));
        let said: Vec<(&str, i64)> = l.items.iter().map(|e| (e.body.as_str(), e.at - looked)).collect();
        assert_eq!(said, vec![("ok", -90_000), ("Are you coming?", -60_000), ("ok", -30_000), ("On my way", 5_400)], "in order, and both oks");
        assert_eq!((&l.items[0].id, &l.items[3].id), (&ids[0], &ids[1]), "kept entries keep their ids, which JoyCreate knows");
        assert_eq!(l.items[0].name, "Mom");
        assert!(!l.sync_texts(store), "the same texts again change nothing");
        assert_eq!(l.newest_text(), looked + 5_400);

        // A later "ok" is a new text.
        assert!(l.sync_texts(vec![t("sms-9", "+15550100001", "ok", looked + 90_000, false)]));
        assert_eq!(l.items.len(), 5);
    }

    #[test]
    fn read_here_stays_read() {
        let mut l = Log::default();
        l.sync_texts(vec![t("sms-1", "+15550100001", "hi", 1_000, false)]);
        assert!(l.items[0].unread);
        assert!(l.read_texts("5550100001"));
        l.sync_texts(vec![t("sms-1", "+15550100001", "hi", 1_000, false)]);
        assert!(!l.items[0].unread, "the texting app still says unread");
        // Read in the texting app.
        l.sync_texts(vec![t("sms-2", "+15550100001", "you there?", 2_000, false)]);
        l.sync_texts(vec![Text { unread: false, ..t("sms-2", "+15550100001", "you there?", 2_000, false) }]);
        assert!(!l.items[1].unread);
    }

    #[test]
    fn older_calls_fill_in_behind_newer_ones() {
        let c = |id: &str, at: i64| Entry { id: id.into(), kind: "call".into(), at, ..Default::default() };
        let mut l = Log::default();
        l.push(c("android-9", 9_000));
        l.push(Entry { live: true, ..c("dialled-in-joy", 1_500) });
        assert_eq!(l.sync_calls(vec![c("android-1", 1_000), c("android-9", 9_000), c("", 2_000)]).len(), 1);
        assert_eq!(l.items.iter().map(|e| e.at).collect::<Vec<_>>(), [1_000, 9_000]);
        assert_eq!(l.calls_to, 9_000);
        assert!(l.sync_calls(vec![]).is_empty());
        assert_eq!(l.calls_to, 9_000);
    }

    #[test]
    fn pictures_join_texts_kept_before_joy_showed_them() {
        let pic = |id: &str| pine_hal::TextFile { id: id.into(), kind: "image".into(), ..Default::default() };
        // As an older Joy kept it: words only.
        let mut l = Log::default();
        l.push(Entry { id: "mms-1-1000".into(), kind: "sms".into(), direction: "in".into(), number: "+15550100001".into(), body: "[Picture]\nLook!".into(), at: 1_000, os: "mms-1".into(), ..Default::default() });
        assert_eq!(l.newest_text(), 0, "looks over everything once more");
        let t = Text { media: vec![pic("part-7")], ..t("mms-1", "+15550100001", "[Picture]\nLook!", 1_000, false) };
        assert!(l.sync_texts(vec![t.clone()]));
        assert_eq!((l.items.len(), l.items[0].media[0].id.as_str(), l.newest_text()), (1, "part-7", 1_000));
        assert!(!l.sync_texts(vec![t]), "and then it's settled");
        assert_eq!(words_only("[Picture]\nLook!"), "Look!");
        assert_eq!(words_only("[Picture]"), "");
    }

    #[test]
    fn a_new_phone_reuses_ids() {
        let mut l = Log::default();
        l.sync_texts(vec![t("sms-1", "+15550100001", "old phone", 1_000, false)]);
        l.sync_texts(vec![t("sms-1", "+15550100002", "new phone", 9_000, false)]);
        l.sync_texts(vec![t("sms-1", "+15550100002", "new phone", 9_000, false)]);
        assert_eq!(l.items.len(), 2);
    }

    #[test]
    fn numbers_and_names() {
        assert_eq!(number_key("+1 (555) 010-0001"), number_key("5550100001"));
        assert_ne!(number_key("shop_123@rbm.goog"), number_key("123"));
    }
}
