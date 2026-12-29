//! Joy's tools for the built-in apps (crates/pine-apps), the offline
//! assistant's rules for them, and how it words their results.
use crate::{tools::ToolSpec, Step, ToolCall};
use serde_json::{json, Value};

fn obj(props: Value, required: &[&str]) -> Value { json!({ "type": "object", "properties": props, "required": required }) }
fn s(d: &str) -> Value { json!({ "type": "string", "description": d }) }

pub fn tools() -> Vec<ToolSpec> {
    let t = |name, description, parameters, sensitive| ToolSpec { name, description, parameters, sensitive };
    vec![
        t("notes.add", "Save a note in the Notes app", obj(json!({ "title": s("optional title"), "body": s("the note") }), &["body"]), false),
        t("notes.append", "Add a line to a note or list (made if it doesn't exist), e.g. the shopping list", obj(json!({ "query": s("note title, e.g. Shopping list"), "text": s("what to add") }), &["query", "text"]), false),
        t("notes.search", "Find notes; an empty query lists the latest", obj(json!({ "query": s("words to look for") }), &[]), false),
        t("notes.delete", "Delete a note", obj(json!({ "query": s("note title") }), &["query"]), true),
        t("clock.timer", "Start a countdown timer", obj(json!({ "duration": s("like '5 minutes' or '1h 30m'"), "label": s("what it's for") }), &["duration"]), false),
        t("clock.alarm", "Set an alarm", obj(json!({ "time": s("like '7:30am'"), "label": s("optional"), "days": s("repeat: weekdays, weekends, every day, or day names; empty for once") }), &["time"]), false),
        t("clock.list", "List alarms and running timers", obj(json!({}), &[]), false),
        t("clock.cancel", "Cancel a timer or alarm", obj(json!({ "what": s("'timer', 'alarm', 'all', or its label") }), &["what"]), false),
        t("clock.stopwatch", "Control the stopwatch", obj(json!({ "do": s("start, stop, lap or reset") }), &["do"]), false),
        t("calendar.add", "Add an event to the calendar", obj(json!({ "title": s("what"), "date": s("today, tomorrow, friday, Dec 3, 2026-12-03"), "time": s("like 3pm; omit for all day"), "place": s("optional") }), &["title"]), false),
        t("calendar.list", "Events on one day", obj(json!({ "date": s("today, tomorrow, friday, Dec 3 ...") }), &[]), false),
        t("calendar.upcoming", "Events in the next days", obj(json!({ "days": { "type": "integer" } }), &[]), false),
        t("calendar.delete", "Delete an event", obj(json!({ "title": s("event title") }), &["title"]), true),
        t("contacts.add", "Save a contact", obj(json!({ "name": s("name"), "phone": s("phone number"), "email": s("optional") }), &["name"]), false),
        t("contacts.find", "Look up a contact's number and email", obj(json!({ "name": s("name") }), &["name"]), false),
        t("contacts.delete", "Delete a contact", obj(json!({ "name": s("name") }), &["name"]), true),
        t("calc.eval", "Calculate: + - * / ^ %, sqrt, sin/cos/tan (degrees), ln, log, pi. '15% of 80' works", obj(json!({ "expression": s("the math") }), &["expression"]), false),
        t("weather.now", "Current weather and the week's forecast, at home or in a named place", obj(json!({ "place": s("city; omit for the user's own") }), &[]), false),
        t("places.find", "Find real places near the phone or in a named city, from the map: restaurants by cuisine, coffee, pharmacies, gas, groceries, banks, hotels, hospitals, shops, or a business by name. Gives each one's name, distance, address, phone number and whether it is open now. Use it for 'find a Chinese restaurant that's open', 'nearest pharmacy', 'is there a Home Depot near me'. To call one, follow with phone.dial; for the way there, store.run with Maps",
            obj(json!({ "what": s("what to look for, e.g. 'chinese restaurant', 'pharmacy', 'Walgreens'"), "near": s("a city or area; omit to search around the phone"), "open_now": { "type": "boolean", "description": "true to keep only places known to be open right now" } }), &["what"]), false),
        t("web.search", "Search the web (DuckDuckGo) and read the results yourself: titles, sites and snippets. Use it for facts, news, prices, reviews, a business's phone number or opening hours, anything you don't know. Add the city for local things ('Golden Wok Casa Grande phone number'). Then answer in your own words",
            obj(json!({ "query": s("the search words") }), &["query"]), false),
        t("web.read", "Read the text of one web page, e.g. a result from web.search, when the snippet isn't enough", obj(json!({ "url": s("the page's https address") }), &["url"]), false),
        t("weather.place", "Set the user's home city for weather", obj(json!({ "name": s("city, region") }), &["name"]), false),
        t("browser.open", "Show the owner a web page or a web search in the browser (you don't see the page; to read results yourself use web.search)", obj(json!({ "url": s("web address or search words") }), &["url"]), false),
        t("files.mkdir", "Make a new folder in Files", obj(json!({ "name": s("folder name") }), &["name"]), false),
        t("files.list", "List files in a folder (empty path = top)", obj(json!({ "path": s("folder, e.g. Documents") }), &[]), false),
        t("files.read", "Read a text file", obj(json!({ "path": s("e.g. Documents/todo.txt") }), &["path"]), false),
        t("apps.today", "The user's day at a glance: weather, today's events, next alarm, pinned notes, battery. Use for 'what's my day', 'good morning', briefings", obj(json!({}), &[]), false),
        t("store.launch", "Open any app by name: one on the phone (TikTok, Instagram, Facebook, Gmail, games...) or from the Joy Store. If the phone doesn't have it, this opens its page in the app store", obj(json!({ "app": s("app name") }), &["app"]), false),
        t("store.run", "Do something inside a Joy Store app: open a WhatsApp chat with a contact to message or call them, search YouTube, find a place on Maps, look up on Wikipedia, open a Telegram chat by username", obj(json!({ "app": s("app name"), "q": s("the search words, place, username, or the contact's name for WhatsApp"), "text": s("for WhatsApp: a message to put in the chat, ready to send") }), &["app", "q"]), false),
        t("store.catalog", "List Joy Store apps and which are installed", obj(json!({}), &[]), false),
        t("store.install", "Get an app: puts a Joy Store app on the home screen, and opens the app store page of one the phone doesn't have yet (the owner taps Install there)", obj(json!({ "app": s("app name") }), &["app"]), false),
        t("store.remove", "Take an app off the home screen", obj(json!({ "app": s("app name") }), &["app"]), true),
        t("files.write", "Save text to a new file in Documents", obj(json!({ "name": s("file name"), "text": s("contents") }), &["name", "text"]), false),
        t("writer.new", "Make a Word document (.docx) in Writer, saved in Documents and opened on screen. Use for letters, reports, resumes, essays. text is Markdown: '# Heading', '## Subheading', '- bullet', '1. numbered', '> quote', **bold**, *italic*", obj(json!({ "title": s("document name"), "text": s("the whole document in Markdown") }), &["title", "text"]), false),
        t("writer.list", "List Word documents on the phone (Documents, Downloads)", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("writer.read", "Read a Word document. Each paragraph comes numbered [n]; tables and pictures too", obj(json!({ "query": s("document name") }), &["query"]), false),
        t("writer.set", "Change one paragraph of a document (by its [n] from writer.read)", obj(json!({ "query": s("document name"), "paragraph": { "type": "integer" }, "text": s("new text, may use **bold** *italic*"), "kind": s("optional: title, h1, h2, h3, body, bullet, number, quote") }), &["query", "paragraph", "text"]), false),
        t("writer.add", "Add paragraphs to a document (Markdown), at the end or after paragraph n", obj(json!({ "query": s("document name"), "text": s("Markdown text"), "after": { "type": "integer", "description": "add after this paragraph number; omit for the end" } }), &["query", "text"]), false),
        t("writer.rewrite", "Replace a whole document's text (Markdown). Read it first; put a line [[n]] where picture or table n should stay", obj(json!({ "query": s("document name"), "text": s("the new document in Markdown") }), &["query", "text"]), false),
        t("writer.open", "Show a document on screen in Writer", obj(json!({ "query": s("document name") }), &["query"]), false),
        t("writer.delete", "Delete a document from the phone", obj(json!({ "query": s("document name") }), &["query"]), true),
        t("sheets.new", "Make an Excel spreadsheet (.xlsx) in Sheets, saved in Documents and opened on screen. Use for budgets, trackers, lists, tables. csv: rows of cells, commas between them; a cell may be a formula like =SUM(B2:B9)", obj(json!({ "title": s("spreadsheet name"), "csv": s("the cells, one row per line"), "sheet": s("optional first sheet name") }), &["title", "csv"]), false),
        t("sheets.list", "List spreadsheets on the phone (Excel, CSV)", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("sheets.read", "Read a spreadsheet's cells (each as B3=value, with its formula)", obj(json!({ "query": s("spreadsheet name"), "sheet": s("optional sheet name") }), &["query"]), false),
        t("sheets.set", "Change one cell: a number, text, or a formula like =A2*B2", obj(json!({ "query": s("spreadsheet name"), "cell": s("like B3"), "value": s("what goes in it"), "sheet": s("optional sheet name") }), &["query", "cell", "value"]), false),
        t("sheets.fill", "Write a block of cells from CSV text, starting at a cell (top-left)", obj(json!({ "query": s("spreadsheet name"), "cell": s("top-left cell, like A10"), "csv": s("rows of cells"), "sheet": s("optional sheet name") }), &["query", "csv"]), false),
        t("sheets.add_sheet", "Add a sheet (tab) to a spreadsheet", obj(json!({ "query": s("spreadsheet name"), "name": s("new sheet's name") }), &["query", "name"]), false),
        t("sheets.open", "Show a spreadsheet on screen in Sheets", obj(json!({ "query": s("spreadsheet name") }), &["query"]), false),
        t("sheets.delete", "Delete a spreadsheet from the phone", obj(json!({ "query": s("spreadsheet name") }), &["query"]), true),
        t("slides.new", "Make a PowerPoint deck (.pptx) in Slides, saved in Documents and opened on screen. outline: '# Slide title' starts each slide, '- point' lines are its bullets (a tab before '- ' for a sub-point). The first slide is a title slide; one plain line under it is its subtitle", obj(json!({ "title": s("deck name"), "outline": s("the slides, as above") }), &["title", "outline"]), false),
        t("slides.list", "List PowerPoint decks on the phone", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("slides.read", "Read a deck: every slide's text, with each box numbered [box n]", obj(json!({ "query": s("deck name") }), &["query"]), false),
        t("slides.set", "Change the text of one box on a slide (box from slides.read; or what: title/body). One line per point, '- ' for a sub-point", obj(json!({ "query": s("deck name"), "slide": { "type": "integer" }, "box": { "type": "integer" }, "what": s("title or body, when no box"), "text": s("new text") }), &["query", "slide", "text"]), false),
        t("slides.add_slide", "Add a slide with a title and bullet points, at the end or after slide n", obj(json!({ "query": s("deck name"), "title": s("slide title"), "text": s("points, one per line"), "after": { "type": "integer" } }), &["query", "title"]), false),
        t("slides.move", "Move a slide to another place", obj(json!({ "query": s("deck name"), "slide": { "type": "integer" }, "to": { "type": "integer" } }), &["query", "slide", "to"]), false),
        t("slides.remove_slide", "Remove one slide from a deck", obj(json!({ "query": s("deck name"), "slide": { "type": "integer" } }), &["query", "slide"]), true),
        t("slides.open", "Show a deck on screen in Slides", obj(json!({ "query": s("deck name") }), &["query"]), false),
        t("slides.delete", "Delete a deck from the phone", obj(json!({ "query": s("deck name") }), &["query"]), true),
        t("photo.list", "List pictures on the phone (Pictures, Downloads)", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("photo.open", "Show a picture in the Photo editor (crop, rotate, light, color)", obj(json!({ "query": s("picture name") }), &["query"]), false),
        t("vector.list", "List drawings (.svg) on the phone (Documents, Pictures, Downloads)", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("vector.open", "Show a drawing (.svg) in Vector to edit (shapes, colors, pen, text)", obj(json!({ "query": s("drawing name") }), &["query"]), false),
        t("vector.new", "Start a new blank drawing in Vector", obj(json!({ "name": s("name for the drawing") }), &[]), false),
        t("layout.list", "List page layouts (flyers, posters, brochures; .designcraft) on the phone", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("layout.open", "Show a page layout (flyer, poster) on screen in Page Layout", obj(json!({ "query": s("layout name") }), &["query"]), false),
        t("layout.read", "Read a page layout: every text on every page, each numbered [text n]", obj(json!({ "query": s("layout name") }), &["query"]), false),
        t("layout.set", "Change the words of one text in a page layout (n from layout.read). One line per paragraph; the look stays", obj(json!({ "query": s("layout name"), "story": { "type": "integer" }, "text": s("new words") }), &["query", "story", "text"]), false),
        t("pdf.list", "List PDF files on the phone (Documents, Downloads)", obj(json!({ "query": s("words in the name; empty for all") }), &[]), false),
        t("pdf.open", "Show a PDF on screen in the PDF app", obj(json!({ "query": s("PDF name") }), &["query"]), false),
        t("pdf.delete", "Delete a PDF from the phone", obj(json!({ "query": s("PDF name") }), &["query"]), true),
    ]
}

pub fn describe(c: &ToolCall) -> Option<String> {
    let a = |k: &str| c.args.get(k).and_then(Value::as_str).unwrap_or("?").to_string();
    Some(match c.name.as_str() {
        "notes.delete" => format!("delete the note \"{}\"", a("query")),
        "calendar.delete" => format!("delete \"{}\" from your calendar", a("title")),
        "contacts.delete" => format!("delete {} from your contacts", a("name")),
        "clock.timer" => format!("start a {} timer", a("duration")),
        "clock.alarm" => format!("set an alarm for {}", a("time")),
        "notes.add" => "save that note".into(),
        "store.remove" => format!("remove {} from your home screen", a("app")),
        "writer.delete" => format!("delete the document \"{}\"", a("query")),
        "sheets.delete" => format!("delete the spreadsheet \"{}\"", a("query")),
        "slides.delete" => format!("delete the deck \"{}\"", a("query")),
        "slides.remove_slide" => format!("remove slide {} from \"{}\"", a("slide"), a("query")),
        "pdf.delete" => format!("delete the PDF \"{}\"", a("query")),
        _ => return None,
    })
}

fn call(name: &str, args: Value) -> Option<Step> { Some(Step::Call(ToolCall { name: name.into(), args })) }

fn after<'a>(t: &'a str, lower: &str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find(|p| lower.starts_with(*p)).map(|p| t[p.len()..].trim()).filter(|r| !r.is_empty())
}

fn strip_end<'a>(s: &'a str, ends: &[&str]) -> &'a str {
    let l = s.to_lowercase();
    for e in ends { if l.ends_with(e) { return s[..s.len() - e.len()].trim() } }
    s
}

/// Spoken math -> symbols.
fn mathify(s: &str) -> String {
    let mut m = format!(" {} ", s.to_lowercase().trim_end_matches(['?', '.']));
    for (w, r) in [(" plus ", "+"), (" minus ", "-"), (" times ", "*"), (" multiplied by ", "*"), (" divided by ", "/"), (" over ", "/"),
        (" squared", "^2"), (" cubed", "^3"), (" to the power of ", "^"), (" square root of ", " sqrt "), (" percent", "%"), (" x ", "*"), ("% tip on ", "% of "), ("% tip for ", "% of "), ("% of a ", "% of "), ("$", "")] {
        m = m.replace(w, r);
    }
    m.trim().to_string()
}

fn looks_like_math(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit()) && (s.contains(['+', '-', '*', '/', '^', '%', '×', '÷', '√']) || s.contains("sqrt") || s.contains(" of ") || s.ends_with('!'))
        && s.chars().all(|c| c.is_ascii_digit() || " .,+-*/^%()×÷√!".contains(c) || c.is_ascii_alphabetic())
        && s.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).all(|w| ["of", "sqrt", "pi", "sin", "cos", "tan", "ln", "log", "e", "x"].contains(&w))
}

/// The offline assistant's rules for the apps. `t` is the request, `lower` the same lowercased.
pub fn parse(t: &str, lower: &str) -> Option<Step> {
    let l = lower.trim_end_matches(['?', '.', '!']).trim();
    let t = t.trim().trim_end_matches(['?', '.', '!']).trim();

    if let Some(step) = places_rule(t, l) { return Some(step) }

    if let Some(q) = after(t, l, &["translate "]) { return call("store.run", json!({ "app": "translate", "q": q })) }

    // The day's briefing.
    if ["what's my day", "whats my day", "my day look", "good morning", "brief me", "briefing", "what's up today", "what's today look", "catch me up", "what did i miss"].iter().any(|w| l.contains(w)) {
        return call("apps.today", json!({}));
    }

    // Joy Store apps.
    if let Some(app) = after(t, l, &["install ", "download ", "get the app "]) {
        return call("store.install", json!({ "app": strip_end(app, &[" from the store", " from the joy store", " app"]) }));
    }
    if let Some(app) = after(t, l, &["uninstall ", "remove the app "]) { return call("store.remove", json!({ "app": strip_end(app, &[" app"]) })) }
    if l.contains("joy store") || l.contains("app store") || l.contains("play store") || l.contains("what apps") || l.contains("which apps") {
        return call("store.catalog", json!({}));
    }
    // "search tiktok for recipes", "find lofi on facebook"; "google maps" is Google's, not OpenStreetMap.
    for (app, w) in [("google-maps", "google maps"), ("tiktok", "tiktok"), ("facebook", "facebook"), ("reddit", "reddit"), ("amazon", "amazon")] {
        if let Some(q) = after(t, l, &[&format!("search {w} for ")]) { return call("store.run", json!({ "app": app, "q": q })) }
        if let Some(head) = strip_end_opt(t, &[&format!(" on {w}")]) {
            if let Some(q) = after(head, &head.to_lowercase(), &["search for ", "search ", "find ", "look up "]) { return call("store.run", json!({ "app": app, "q": q })) }
        }
    }
    if ["open google maps", "launch google maps", "google maps"].contains(&l) { return call("store.launch", json!({ "app": "Google Maps" })) }
    for (app, words) in [("whatsapp", &["whatsapp", "whats app"][..]), ("telegram", &["telegram"]), ("youtube", &["youtube"]), ("maps", &["maps", "the map", "openstreetmap"]), ("wikipedia", &["wikipedia"]), ("music", &["spotify"]), ("translate", &["translate"]), ("github", &["github"]), ("element", &["element"]), ("mail", &["proton mail", "my mail", "my email"])] {
        let Some(w) = words.iter().find(|w| l.contains(*w)) else { continue };
        if let Some(rest) = after(t, l, &["remove ", "delete ", "get rid of "]) {
            let rest = rest.to_lowercase();
            if strip_end(rest.trim_start_matches("the "), &[" app", " from my home screen", " from the home screen"]) == *w { return call("store.remove", json!({ "app": app })) }
        }
        if app == "whatsapp" {
            // "send Mom a WhatsApp saying running late", "whatsapp Mom saying hi", "tell Mom on WhatsApp that I'm late"
            let said = [" saying ", " that says ", " message saying ", ": "].iter().find_map(|k| l.find(k).map(|i| (i, i + k.len())));
            let (head, text) = match said { Some((i, j)) => (&t[..i], t[j..].trim()), None => (t, "") };
            let hl = head.to_lowercase();
            let who = ["send ", "message ", "text ", "tell ", "whatsapp ", "whats app "].iter().find(|p| hl.starts_with(*p)).map(|p| &head[p.len()..]).map(|r| {
                let r = strip_end(r, &[" a whatsapp message", " a whatsapp", " a whats app", " a message on whatsapp", " on whatsapp", " on whats app", " via whatsapp", " a message"]);
                r.trim_start_matches("a whatsapp to ").trim_start_matches("a whatsapp message to ").trim()
            }).filter(|r| !r.is_empty() && !text.is_empty());
            if let Some(who) = who { return call("store.run", json!({ "app": app, "q": who, "text": text })) }
        }
        // "search youtube for X", "find X on maps", "look up X on wikipedia", "message @sam on telegram", "translate X"
        let q = l.find(&format!("{w} for ")).map(|i| &t[i + w.len() + 5..])
            .or_else(|| l.find(&format!(" on {w}")).or_else(|| l.find(&format!(" in {w}"))).map(|i| {
                let head = &t[..i];
                let hl = head.to_lowercase();
                ["find ", "search for ", "search ", "look up ", "play ", "show me ", "show ", "message ", "video call ", "call ", "text ", "chat with ", "watch ", "open "].iter().find(|p| hl.starts_with(*p)).map(|p| &head[p.len()..]).unwrap_or(head)
            }))
            .or_else(|| if app == "translate" { after(t, l, &["translate "]) } else { None })
            .or_else(|| if app == "whatsapp" { after(t, l, &["whatsapp call ", "whatsapp ", "whats app "]) } else { None })
            .map(str::trim).filter(|q| !q.is_empty());
        return match q {
            Some(q) => call("store.run", json!({ "app": app, "q": q })),
            None => call("store.launch", json!({ "app": app })),
        };
    }
    for p in ["make a folder called ", "make a folder named ", "create a folder called ", "create a folder named ", "new folder called ", "make a new folder called ", "new folder ", "make a folder ", "create a folder "] {
        if let Some(name) = after(t, l, &[p]) { return call("files.mkdir", json!({ "name": name })) }
    }
    if let Some(q) = after(t, l, &["play some ", "play me some ", "play "]) {
        return call("store.run", json!({ "app": "music", "q": strip_end(q, &[" music", " on spotify"]) }));
    }
    if let Some(q) = after(t, l, &["directions to ", "navigate to ", "where is ", "find a ", "find the nearest "]) {
        return call("store.run", json!({ "app": "maps", "q": q }));
    }

    // Calculator.
    let math = after(t, l, &["calculate ", "compute ", "what's ", "whats ", "what is ", "how much is ", "solve "]).unwrap_or(t);
    let m = mathify(math);
    if looks_like_math(&m) { return call("calc.eval", json!({ "expression": m })) }

    // Timers.
    if let Some(rest) = after(t, l, &["set a timer for ", "set timer for ", "start a timer for ", "timer for ", "set a ", "start a "]) {
        let rl = rest.to_lowercase();
        if let Some(i) = rl.find(" timer").filter(|_| !l.starts_with("set a timer") && !l.starts_with("timer for") && !l.starts_with("set timer") && !l.starts_with("start a timer")) {
            return call("clock.timer", json!({ "duration": &rest[..i], "label": rest[i + 6..].trim().trim_start_matches("for ").trim() }));
        }
        if l.contains("timer for ") {
            let (dur, label) = match rl.find(" for ").or_else(|| rl.find(" to ")) { Some(i) => (&rest[..i], rest[i..].trim().trim_start_matches("for ").trim_start_matches("to ").trim()), None => (rest, "") };
            return call("clock.timer", json!({ "duration": dur, "label": label }));
        }
    }
    if let Some(rest) = after(t, l, &["remind me in ", "in "]) {
        let rl = rest.to_lowercase();
        if let Some(i) = rl.find(" to ").or_else(|| rl.find(" that ")) {
            if l.starts_with("remind me") || l[..].contains(" remind me") {
                return call("clock.timer", json!({ "duration": &rest[..i], "label": rest[i..].trim().trim_start_matches("to ").trim_start_matches("that ") }));
            }
        } else if l.starts_with("remind me in ") {
            return call("clock.timer", json!({ "duration": rest, "label": "Reminder" }));
        }
    }

    // Alarms.
    if let Some(rest) = after(t, l, &["set an alarm for ", "set an alarm at ", "set alarm for ", "alarm for ", "alarm at ", "wake me up at ", "wake me at ", "wake me up ", "set an alarm "]) {
        let (rest, half) = [(" tomorrow morning", "am"), (" in the morning", "am"), (" tomorrow evening", "pm"), (" in the evening", "pm"), (" tomorrow night", "pm"), (" tonight", "pm"), (" tomorrow", ""), (" today", "")]
            .iter().find(|(e, _)| rest.to_lowercase().ends_with(e)).map_or((rest, ""), |(e, h)| (rest[..rest.len() - e.len()].trim(), *h));
        let timed = if half.is_empty() || rest.to_lowercase().ends_with('m') { rest.to_string() } else { format!("{rest}{half}") };
        let rest = timed.as_str();
        let rl = rest.to_lowercase();
        let (time, days) = match rl.find(" every ").or_else(|| rl.find(" on ")) { Some(i) => (&rest[..i], rest[i..].trim()), None => (rest, "") };
        let days = if rl.ends_with(" weekdays") || rl.ends_with(" on weekdays") { "weekdays" } else { days };
        let time = time.trim_end_matches(" on weekdays").trim_end_matches(" weekdays");
        return call("clock.alarm", json!({ "time": time, "days": days }));
    }
    if let Some(rest) = after(t, l, &["remind me at ", "remind me to ", "remind me "]) {
        // "remind me to call the bank at 3pm" / "remind me at 3pm to ..."
        let today = chrono::Local::now().date_naive();
        let (date, time, what) = pine_apps_when(rest, today);
        if let (Some(_), what) = (date, &what) {
            return call("calendar.add", json!({ "text": rest, "title": what }));
        }
        if let Some(tm) = time {
            return call("clock.alarm", json!({ "time": tm, "label": what.trim_start_matches("to ").trim() }));
        }
    }
    if (l.contains("cancel") || l.contains("stop") || l.contains("turn off") || l.contains("delete")) && (l.contains("timer") || l.contains("alarm")) {
        let what = if l.contains("all") { "all" } else if l.contains("timer") { "timer" } else { "alarm" };
        let what = if what == "all" && l.contains("timer") && !l.contains("alarm") { "all timers" } else if what == "all" && l.contains("alarm") && !l.contains("timer") { "all alarms" } else { what };
        return call("clock.cancel", json!({ "what": what }));
    }
    if l.contains("stopwatch") {
        let d = if l.contains("stop") && !l.starts_with("start") { "stop" } else if l.contains("lap") { "lap" } else if l.contains("reset") { "reset" } else { "start" };
        let d = if l.starts_with("stop the stopwatch") || l.starts_with("stop stopwatch") || l.starts_with("pause") { "stop" } else { d };
        return call("clock.stopwatch", json!({ "do": d }));
    }
    if l.contains("alarms") || l.contains("my timer") || l.contains("time left") || l.contains("timers") || l.contains("what alarm") {
        return call("clock.list", json!({}));
    }

    // Writer.
    if let Some(name) = after(t, l, &["new document called ", "new document named ", "new document ", "create a document called ", "make a document called ", "start a document called ", "new doc "]) {
        return call("writer.new", json!({ "title": name, "text": "" }));
    }
    if let Some(name) = after(t, l, &["open the document ", "open document ", "open my document ", "open the doc ", "open doc "]) {
        return call("writer.open", json!({ "query": strip_end(name, &[" in writer", ".docx"]) }));
    }
    if let Some(name) = after(t, l, &["new spreadsheet called ", "new spreadsheet named ", "new spreadsheet ", "create a spreadsheet called ", "make a spreadsheet called ", "new sheet called "]) {
        return call("sheets.new", json!({ "title": name, "csv": "" }));
    }
    if let Some(name) = after(t, l, &["open the spreadsheet ", "open spreadsheet ", "open my spreadsheet ", "open the sheet "]) {
        return call("sheets.open", json!({ "query": strip_end(name, &[" in sheets", ".xlsx", ".csv"]) }));
    }
    if l.contains("my spreadsheets") || l == "spreadsheets" || l.contains("list spreadsheets") || l.contains("show spreadsheets") {
        return call("sheets.list", json!({ "query": "" }));
    }
    // Slides.
    if let Some(name) = after(t, l, &["open the presentation ", "open presentation ", "open the deck ", "open my deck ", "open the slides ", "open the powerpoint "]) {
        return call("slides.open", json!({ "query": strip_end(name, &[" in slides", ".pptx"]) }));
    }
    if l.contains("my presentations") || l.contains("my decks") || l.contains("my slide decks") || l.contains("list presentations") || l.contains("show presentations") {
        return call("slides.list", json!({ "query": "" }));
    }
    // PDF.
    if let Some(name) = after(t, l, &["open the pdf ", "open pdf ", "open my pdf ", "show the pdf ", "show me the pdf "]) {
        return call("pdf.open", json!({ "query": strip_end(name, &[".pdf", " pdf"]) }));
    }
    if l.contains("my pdfs") || l == "pdfs" || l.contains("list pdfs") || l.contains("show pdfs") {
        return call("pdf.list", json!({ "query": "" }));
    }
    if (l.contains("my documents") && !l.contains("folder")) || l == "documents" || l.contains("list documents") || l.contains("show documents") || l.contains("word documents") {
        return call("writer.list", json!({ "query": "" }));
    }

    // Notes.
    if let Some(rest) = after(t, l, &["add ", "put "]) {
        let rl = rest.to_lowercase();
        for marker in [" to my ", " to the ", " on my ", " on the "] {
            if let Some(i) = rl.rfind(marker) {
                let target = rest[i + marker.len()..].trim();
                let tl = target.to_lowercase();
                if tl.ends_with("list") || tl.ends_with("note") {
                    let name = strip_end(target, &[" note"]);
                    let mut title: String = name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
                    title.push_str(&name.chars().skip(1).collect::<String>());
                    return call("notes.append", json!({ "query": title, "text": &rest[..i] }));
                }
                if tl.starts_with("calendar") || tl.starts_with("schedule") {
                    return call("calendar.add", json!({ "text": &rest[..i], "title": "" }));
                }
                if tl.starts_with("contacts") {
                    return contact_add(&rest[..i]);
                }
            }
        }
    }
    if let Some(body) = after(t, l, &["take a note ", "take note ", "make a note ", "add a note ", "new note ", "note to self ", "note: ", "note ", "write down ", "jot down ", "remember that "]) {
        let body = body.trim_start_matches([':', ',']).trim().trim_start_matches("that ").trim();
        return call("notes.add", json!({ "body": body }));
    }
    if let Some(q) = after(t, l, &["find notes about ", "find my notes about ", "search notes for ", "search my notes for ", "find the note ", "find note ", "read the note ", "open note "]) {
        return call("notes.search", json!({ "query": q }));
    }
    if l.contains("my notes") || l == "notes" || l.contains("list notes") || l.contains("show notes") || l.contains("read notes") {
        return call("notes.search", json!({ "query": "" }));
    }
    if let Some(q) = after(t, l, &["delete the note ", "delete note ", "delete my note "]) {
        return call("notes.delete", json!({ "query": q }));
    }

    // Calendar.
    if let Some(rest) = after(t, l, &["schedule ", "new event ", "create an event ", "create event ", "add an event ", "add event ", "book "]) {
        return call("calendar.add", json!({ "text": rest.trim_start_matches("for ").trim_start_matches(": ") , "title": "" }));
    }
    let cal_words = ["calendar", "my schedule", "what do i have", "am i free", "am i busy", "upcoming", "any events", "my day look", "what's next", "whats next", "agenda", "appointments"];
    if cal_words.iter().any(|w| l.contains(w)) {
        let today = chrono::Local::now().date_naive();
        let words: Vec<&str> = l.split_whitespace().collect();
        for i in 0..words.len() {
            let rest = words[i..].join(" ");
            for n in (1..=3).rev() {
                let piece: String = rest.split_whitespace().take(n).collect::<Vec<_>>().join(" ");
                if pine_date(&piece, today) { return call("calendar.list", json!({ "date": piece })) }
            }
        }
        let days = if l.contains("week") { 7 } else if l.contains("month") { 31 } else { 7 };
        return call("calendar.upcoming", json!({ "days": days }));
    }

    // Contacts.
    if let Some(rest) = after(t, l, &["add contact ", "new contact ", "save contact ", "add a contact "]) { return contact_add(rest) }
    // "add Mom 555 0100 to my contacts"
    if let Some(rest) = after(t, l, &["add ", "save ", "put "]) {
        if let Some(who) = strip_end_opt(rest, &[" to my contacts", " to contacts", " in my contacts", " in contacts", " as a contact"]) { return contact_add(who) }
    }
    if let Some(rest) = after(t, l, &["save "]) {
        let rl = rest.to_lowercase();
        if let Some(i) = rl.find("'s number as ").or_else(|| rl.find("’s number as ")) {
            return call("contacts.add", json!({ "name": &rest[..i], "phone": &rest[i + 13..] }));
        }
        if let Some(i) = rl.find(" as ") {
            let (a, b) = (&rest[..i], &rest[i + 4..]);
            if pine_number(a) { return call("contacts.add", json!({ "name": b, "phone": a })) }
        }
    }
    for p in ["what's ", "whats ", "what is ", "find ", "look up ", "get "] {
        if let Some(rest) = after(t, l, &[p]) {
            let rl = rest.to_lowercase();
            for suffix in ["'s number", "’s number", "'s phone number", "'s phone", "'s email", "'s contact"] {
                if let Some(i) = rl.find(suffix) { return call("contacts.find", json!({ "name": &rest[..i] })) }
            }
            if p == "find " || p == "look up " {
                if let Some(n) = rl.strip_prefix("contact ") { return call("contacts.find", json!({ "name": n })) }
            }
        }
    }
    if let Some(n) = after(t, l, &["delete contact ", "remove contact "]) { return call("contacts.delete", json!({ "name": n })) }
    if l.contains("my contacts") || l == "contacts" { return call("contacts.find", json!({ "name": "" })) }

    // Weather.
    if let Some(city) = after(t, l, &["set my city to ", "my city is ", "i live in ", "set weather to ", "set my location to "]) {
        return call("weather.place", json!({ "name": city }));
    }
    if ["weather", "forecast", "will it rain", "is it going to rain", "going to snow", "will it snow", "temperature outside", "how hot is it", "how cold is it", "do i need an umbrella", "do i need a jacket"].iter().any(|w| l.contains(w)) {
        let place = l.rfind(" in ").map(|i| t[i + 4..].trim()).filter(|p| !p.is_empty() && !["the morning", "the afternoon", "the evening"].contains(p))
            .map(|p| strip_end(p, &[" today", " tomorrow", " this week", " now", " right now"]));
        return call("weather.now", match place { Some(p) => json!({ "place": p }), None => json!({}) });
    }

    // Browser.
    if let Some(q) = after(t, l, &["search the web for ", "search the internet for ", "search online for ", "google ", "search for ", "look up ", "search ", "browse to ", "browse ", "go to ", "open website ", "open the website ", "open "]) {
        let ql = q.to_lowercase();
        let webby = l.starts_with("search") || l.starts_with("google") || l.starts_with("brows") || l.starts_with("go to")
            || ql.starts_with("http") || (!ql.contains(' ') && ql.contains('.') ) || l.starts_with("open website") || l.starts_with("open the website");
        if webby && !ql.starts_with("my ") { return call("browser.open", json!({ "url": strip_end(q, &[" online", " on the web", " in the browser", " in chromium"]) })) }
    }

    // Files.
    if l.contains("my files") || l == "files" || l.contains("list files") || l.contains("show files") {
        return call("files.list", json!({}));
    }
    if let Some(dir) = after(t, l, &["what's in ", "whats in ", "what is in ", "show me ", "list "]) {
        let d = dir.trim_start_matches("my ").trim_start_matches("the ");
        let d = strip_end(d, &[" folder"]);
        if ["documents", "downloads", "pictures", "music"].contains(&d.to_lowercase().as_str()) {
            let mut name = d.to_string();
            if let Some(f) = name.get_mut(0..1) { f.make_ascii_uppercase() }
            return call("files.list", json!({ "path": name }));
        }
    }
    None
}

fn contact_add(rest: &str) -> Option<Step> {
    // "Sam Lee 555 0100" / "Sam Lee, +1 555 0100" / "Sam with number 555..."
    let words: Vec<&str> = rest.split_whitespace().collect();
    let first_num = words.iter().position(|w| w.chars().any(|c| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || "+-().".contains(c)));
    let (name, phone) = match first_num {
        Some(i) => (words[..i].join(" "), words[i..].join(" ")),
        None => (rest.to_string(), String::new()),
    };
    let name = strip_end(name.trim_end_matches(','), &[" with number", " number", " at", " phone"]).to_string();
    // "add mom ..." is typed in lower case; a contact's name gets capitals.
    let name = if name.chars().any(char::is_uppercase) { name } else {
        name.split(' ').map(|w| { let mut c = w.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()) }).collect::<Vec<_>>().join(" ")
    };
    call("contacts.add", json!({ "name": name, "phone": phone }))
}

/// "find a chinese restaurant that's open", "nearest pharmacy", "gas near me", "pizza in Tempe":
/// a search of the map (pine_apps::places). Only when the words point at a place nearby, so
/// "find my pizza notes" stays with Notes.
fn places_rule(t: &str, l: &str) -> Option<Step> {
    let nearish = [" near me", " nearby", " near here", " around here", " close by", " close to me", "nearest ", "closest ", " open now", " open right now",
        " that's open", " thats open", " that is open", " open near", " open late", " open tonight"].iter().any(|w| l.contains(w));
    let leads = ["find me ", "find ", "where is ", "where's ", "where can i get ", "where can i find ", "is there ", "are there ", "look for ", "i need ", "show me ", "get me "];
    let lead = leads.iter().find(|p| l.starts_with(*p));
    if !nearish && lead.is_none() { return None }
    // "find coffee shops on Maps", "search pizza on YouTube": the owner named the app.
    if [" on maps", " on google", " on youtube", " on wikipedia", " on the web", " online", " in maps"].iter().any(|w| l.contains(w)) { return None }
    let mut what = lead.map(|p| &t[p.len()..]).unwrap_or(t).trim();
    // "... and call them": the search comes first; the call needs the owner's pick.
    for cut in [" and call ", " and give ", " and get ", " and tell ", " and show ", " then call ", " so i can "] {
        if let Some(i) = what.to_lowercase().find(cut) { what = what[..i].trim() }
    }
    // "pizza in Tempe", "a pharmacy near downtown Phoenix": a named area.
    let wl = what.to_lowercase();
    let mut near = None;
    for sep in [" in ", " near ", " around ", " close to "] {
        if let Some(i) = wl.rfind(sep) {
            let place = what[i + sep.len()..].trim();
            let pl = place.to_lowercase();
            if ["me", "here", "by", "my area", "the area", "town", "my house", "my location", "home", "us"].contains(&pl.as_str()) || pl.is_empty() { what = what[..i].trim(); break }
            if place.chars().next().is_some_and(char::is_alphabetic) && !pl.starts_with("the ") && !pl.starts_with("my ") {
                near = Some(strip_end(place, &[" that's open", " thats open", " that is open", " open now", " right now", " tonight", " today"]).to_string());
                what = what[..i].trim();
                break;
            }
        }
    }
    let ask = pine_apps::places::understand(what);
    // Without "near me" and the like, only a kind of place the map knows counts ("find a pharmacy").
    let other = [" note", " file", " contact", " email", " message", " photo", " document", " alarm", " timer", " event", " my "].iter().any(|w| format!(" {l}").contains(w));
    if !nearish && near.is_none() && (ask.kind == "place" || other) { return None }
    if what.is_empty() { return None }
    let mut args = json!({ "what": what });
    if let Some(n) = near { args["near"] = json!(n) }
    if l.contains(" open") && !l.contains(" opening") && !l.contains(" open the ") { args["open_now"] = json!(true) }
    call("places.find", args)
}

fn strip_end_opt<'a>(s: &'a str, ends: &[&str]) -> Option<&'a str> {
    let l = s.to_lowercase();
    ends.iter().find(|e| l.ends_with(*e)).and_then(|e| s.get(..s.len() - e.len())).map(str::trim)
}

// Small copies of pine-apps helpers so pine-agent stays free of app code.
fn pine_number(s: &str) -> bool {
    s.chars().filter(char::is_ascii_digit).count() >= 3 && s.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
}

fn pine_date(s: &str, today: chrono::NaiveDate) -> bool { pine_apps::when::parse_date(s, today).is_some() }

fn pine_apps_when(s: &str, today: chrono::NaiveDate) -> (Option<chrono::NaiveDate>, Option<String>, String) {
    let (d, t, rest) = pine_apps::when::split_when(s, today);
    (d, t.map(|t| t.format("%-I:%M%P").to_string()), rest)
}

fn list(v: &Value, f: impl Fn(&Value) -> String) -> String {
    v.as_array().into_iter().flatten().map(f).collect::<Vec<_>>().join("; ")
}

pub fn summarize(name: &str, r: &Value) -> Option<String> {
    let st = |v: &Value| v.as_str().unwrap_or("").to_string();
    Some(match name {
        "calc.eval" => format!("{} = {}", st(&r["expression"]), st(&r["result"])),
        "notes.add" => format!("Saved the note \"{}\".", st(&r["title"])),
        "writer.new" => format!("Made \"{}\" in Writer.", st(&r["name"]).trim_end_matches(".docx")),
        "writer.open" => format!("Opened \"{}\" in Writer ({} words).", st(&r["name"]), r["words"]),
        "writer.list" => {
            let n = r.as_array().map_or(0, Vec::len);
            if n == 0 { "No documents on the phone yet.".into() } else { format!("{n} document(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "writer.set" => format!("Changed paragraph {}.", r["changed"]),
        "writer.add" => format!("Added {} paragraph(s).", r["added"]),
        "writer.rewrite" => format!("Rewrote \"{}\" ({} words).", st(&r["name"]), r["words"]),
        "writer.delete" => format!("Deleted {}.", st(&r["deleted"])),
        "sheets.new" => format!("Made \"{}\" in Sheets.", st(&r["name"]).trim_end_matches(".xlsx")),
        "sheets.open" => format!("Opened \"{}\" in Sheets.", st(&r["name"])),
        "sheets.list" => {
            let n = r.as_array().map_or(0, Vec::len);
            if n == 0 { "No spreadsheets on the phone yet.".into() } else { format!("{n} spreadsheet(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "sheets.set" => format!("{} now shows {}.", st(&r["cell"]), st(&r["shows"])),
        "sheets.fill" => format!("Filled {} cells from {}.", r["cells"], st(&r["from"])),
        "sheets.add_sheet" => format!("Added the sheet {}.", st(&r["sheet"])),
        "sheets.delete" => format!("Deleted {}.", st(&r["deleted"])),
        "slides.new" => format!("Made \"{}\" in Slides ({} slides).", st(&r["name"]).trim_end_matches(".pptx"), r["slides"]),
        "slides.open" => format!("Opened \"{}\" in Slides ({} slides).", st(&r["name"]), r["slides"]),
        "slides.list" => {
            let n = r.as_array().map(Vec::len).unwrap_or(0);
            if n == 0 { "No slide decks on the phone yet.".into() } else { format!("{n} deck(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "slides.set" => format!("Changed slide {}.", r["slide"]),
        "slides.add_slide" => format!("Added slide {}.", r["added"]),
        "slides.move" => format!("Moved slide {} to {}.", r["moved"], r["to"]),
        "slides.remove_slide" => format!("Removed slide {}.", r["removed"]),
        "slides.delete" => format!("Deleted {}.", st(&r["deleted"])),
        "photo.open" => format!("Opened {} in Photo.", st(&r["name"])),
        "photo.list" => {
            let n = r.as_array().map(Vec::len).unwrap_or(0);
            if n == 0 { "No pictures on the phone yet.".into() } else { format!("{n} picture(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "vector.open" => format!("Opened {} in Vector.", st(&r["name"])),
        "vector.new" => format!("Started {} in Vector.", st(&r["path"]).rsplit('/').next().unwrap_or("a drawing")),
        "layout.open" => format!("Opened {} in Page Layout ({} page(s)).", st(&r["name"]), r["pages"]),
        "layout.set" => "Changed the text.".to_string(),
        "layout.list" => {
            let n = r.as_array().map(Vec::len).unwrap_or(0);
            if n == 0 { "No page layouts on the phone yet.".into() } else { format!("{n} layout(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "vector.list" => {
            let n = r.as_array().map(Vec::len).unwrap_or(0);
            if n == 0 { "No drawings on the phone yet.".into() } else { format!("{n} drawing(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "pdf.open" => format!("Opened \"{}\" in PDF ({}).", st(&r["name"]).trim_end_matches(".pdf"), st(&r["size"])),
        "pdf.list" => {
            let n = r.as_array().map(Vec::len).unwrap_or(0);
            if n == 0 { "No PDFs on the phone yet.".into() } else { format!("{n} PDF(s): {}.", list(r, |x| st(&x["name"]))) }
        }
        "pdf.delete" => format!("Deleted {}.", st(&r["deleted"])),
        "notes.append" => format!("Added to {}.", st(&r["title"])),
        "notes.delete" => format!("Deleted the note \"{}\".", st(&r["deleted"])),
        "notes.search" => {
            let n = r.as_array().map_or(0, Vec::len);
            if n == 0 { "No notes found.".into() } else {
                format!("{n} note(s): {}", list(r, |x| {
                    let body: String = st(&x["body"]).lines().filter(|l| l.trim() != st(&x["title"])).collect::<Vec<_>>().join(", ");
                    if body.is_empty() { st(&x["title"]) } else { format!("{} ({})", st(&x["title"]), body.chars().take(80).collect::<String>()) }
                }))
            }
        }
        "clock.timer" => {
            let l = st(&r["label"]);
            format!("Timer set for {}{}.", st(&r["duration"]), if l.is_empty() { String::new() } else { format!(" ({l})") })
        }
        "clock.alarm" => {
            let rep = st(&r["repeat"]);
            format!("Alarm set for {}{}, rings {}.", st(&r["time"]), if rep == "Once" { String::new() } else { format!(", {}", rep.to_lowercase()) }, st(&r["rings"]))
        }
        "clock.cancel" => format!("Cancelled {}.", if r["cancelled"] == 1 { "it".to_string() } else { format!("{} of them", r["cancelled"]) }),
        "clock.stopwatch" => format!("Stopwatch {} at {}.", if r["running"] == true { "running" } else { "stopped" }, st(&r["elapsed"])),
        "clock.list" => {
            let a = list(&r["alarms"], |x| format!("{} {} ({})", st(&x["time"]), st(&x["repeat"]).to_lowercase(), if x["enabled"] == true { "on" } else { "off" }));
            let t = list(&r["timers"], |x| format!("{} left{}", st(&x["left"]), if st(&x["label"]).is_empty() { String::new() } else { format!(" on {}", st(&x["label"])) }));
            match (a.is_empty(), t.is_empty()) {
                (true, true) => "No alarms or timers.".into(),
                (false, true) => format!("Alarms: {a}."),
                (true, false) => format!("Timers: {t}."),
                _ => format!("Alarms: {a}. Timers: {t}."),
            }
        }
        "calendar.add" => {
            let place = st(&r["place"]);
            let day = st(&r["day"]);
            let day = if day == "Today" || day == "Tomorrow" { day.to_lowercase() } else { format!("on {day}") };
            format!("Added \"{}\" {}{}{}.", st(&r["title"]), day,
                if r["time"] == "All day" { String::new() } else { format!(" at {}", st(&r["time"])) },
                if place.is_empty() { String::new() } else { format!(" at {place}") })
        }
        "calendar.list" => {
            let day = st(&r["date"]);
            let l = list(&r["events"], |x| if x["time"] == "All day" { st(&x["title"]) } else { format!("{} {}", st(&x["time"]), st(&x["title"])) });
            if l.is_empty() { format!("Nothing on your calendar {}.", if day == "Today" || day == "Tomorrow" { day.to_lowercase() } else { format!("on {day}") }) } else { format!("{day}: {l}.") }
        }
        "calendar.upcoming" => {
            let l = list(&r["events"], |x| format!("{} {}{}", st(&x["day"]), if x["time"] == "All day" { String::new() } else { format!("{} ", st(&x["time"])) }, st(&x["title"])));
            if l.is_empty() { format!("Nothing on your calendar in the next {} days.", r["days"]) } else { format!("Coming up: {l}.") }
        }
        "calendar.delete" => format!("Deleted \"{}\" from your calendar.", st(&r["deleted"])),
        "contacts.add" => format!("Saved {}{}.", st(&r["name"]), if st(&r["phone"]).is_empty() { String::new() } else { format!(", {}", st(&r["phone"])) }),
        "contacts.find" => {
            let l = list(r, |x| {
                let mut s = st(&x["name"]);
                if !st(&x["phone"]).is_empty() { s += &format!(": {}", st(&x["phone"])) }
                if !st(&x["email"]).is_empty() { s += &format!(", {}", st(&x["email"])) }
                s
            });
            if l.is_empty() { "I couldn't find that contact. Say \"add contact Sam 555 0100\" to save one.".into() } else { l }
        }
        "contacts.delete" => format!("Deleted {} from your contacts.", st(&r["deleted"])),
        "weather.now" => st(&r["text"]),
        "web.search" => st(&r["text"]),
        "web.read" => { let t = st(&r["text"]); format!("{}: {}", st(&r["title"]), t.chars().take(600).collect::<String>()) }
        "places.find" => {
            let mut text = st(&r["text"]);
            if r["places"].as_array().is_some_and(|p| p.iter().any(|x| !st(&x["dial"]).is_empty())) { text += "\nSay \"call\" and the number to ring one." }
            else if r["places"].as_array().is_some_and(|p| !p.is_empty()) { text += "\nThe map lists no phone numbers for these. Say \"find\" and the name \"on Maps\" to open its page." }
            text
        }
        "weather.place" => format!("Weather is set to {}{}.", st(&r["name"]), if st(&r["region"]).is_empty() { String::new() } else { format!(", {}", st(&r["region"])) }),
        "browser.open" => if r["opened"] == true { format!("Opened {}.", crate_host(&st(&r["launch"]))) } else { format!("Here's the page: {}", st(&r["launch"])) },
        "files.mkdir" => format!("Made the folder {}.", st(&r["made"])),
        "files.list" => {
            let l = list(r, |x| if x["folder"] == true { format!("{}/", st(&x["name"])) } else { st(&x["name"]) });
            if l.is_empty() { "That folder is empty.".into() } else { l }
        }
        "files.read" => match r["text"].as_str() { Some(t) => format!("{}:\n{t}", st(&r["name"])), None => format!("{} ({}) isn't a text file.", st(&r["name"]), st(&r["size"])) },
        "files.write" => format!("Saved {}.", st(&r["saved"])),
        "store.launch" | "store.run" if r["opened"] == true && r["hint"].is_string() => st(&r["hint"]),
        "store.launch" | "store.run" => if r["opened"] == true { format!("Opened {}.", st(&r["app"])) } else { format!("{}: {}", st(&r["app"]), st(&r["launch"])) },
        "store.install" if r["hint"].is_string() => st(&r["hint"]),
        "store.install" => if r["already"] == true { format!("{} is already on your home screen.", st(&r["installed"])) } else { format!("{} is on your home screen now.", st(&r["installed"])) },
        "store.remove" => format!("Removed {}.", st(&r["removed"])),
        "store.catalog" => {
            let have = list(&json!(r.as_array().into_iter().flatten().filter(|x| x["installed"] == true).collect::<Vec<_>>()), |x| st(&x["name"]));
            let more = list(&json!(r.as_array().into_iter().flatten().filter(|x| x["installed"] != true).collect::<Vec<_>>()), |x| st(&x["name"]));
            format!("Installed: {}. In the Joy Store: {}. Say \"install Maps\" to add one.", if have.is_empty() { "none".into() } else { have.replace("; ", ", ") }, more.replace("; ", ", "))
        }
        "apps.today" => {
            let mut s = format!("Good {}! It's {}.", st(&r["part"]), st(&r["date"]));
            if let Some(w) = r["weather"].as_str() { s += &format!(" {w}") }
            let ev: Vec<String> = r["events"].as_array().into_iter().flatten().map(st).collect();
            s += &match ev.len() { 0 => " Nothing on your calendar today.".to_string(), 1 => format!(" One thing today: {}.", ev[0]), n => format!(" {n} things today: {}.", ev.join(", ")) };
            if let Some(n) = r["tomorrow"].as_u64().filter(|n| *n > 0) { s += &format!(" {n} event{} tomorrow.", if n == 1 { "" } else { "s" }) }
            if let Some(a) = r["alarm"].as_str() { s += &format!(" Next alarm at {a}.") }
            if let Some(n) = r["timers"].as_u64().filter(|n| *n > 0) { s += &format!(" {n} timer{} running.", if n == 1 { "" } else { "s" }) }
            let pinned: Vec<String> = r["pinned"].as_array().into_iter().flatten().map(st).collect();
            if !pinned.is_empty() { s += &format!(" Pinned notes: {}.", pinned.join(", ")) }
            if let Some(p) = r["battery"]["percent"].as_u64() { s += &format!(" Battery {p}%{}.", if p < 25 && r["battery"]["charging"] != true { ", worth charging" } else { "" }) }
            s
        }
        _ => return None,
    })
}

fn crate_host(url: &str) -> String { pine_apps::browser::host(url) }

#[cfg(test)]
mod tests {
    use super::*;
    fn p(t: &str) -> (String, Value) {
        match parse(t, &t.to_lowercase()) { Some(Step::Call(c)) => (c.name, c.args), o => panic!("{t}: {o:?}") }
    }

    #[test]
    fn understands_app_requests() {
        assert_eq!(p("what's 15% of 80?"), ("calc.eval".into(), json!({ "expression": "15% of 80" })));
        assert_eq!(p("calculate 12 times 7").1["expression"], "12*7");
        assert_eq!(p("set a timer for 5 minutes").1["duration"], "5 minutes");
        assert_eq!(p("set a 10 minute timer for pasta"), ("clock.timer".into(), json!({ "duration": "10 minute", "label": "pasta" })));
        assert_eq!(p("remind me in 20 minutes to check the oven").1, json!({ "duration": "20 minutes", "label": "check the oven" }));
        assert_eq!(p("wake me up at 6:30am").1["time"], "6:30am");
        assert_eq!(p("set an alarm for 7am every weekday").1["days"], "every weekday");
        assert_eq!(p("cancel my timer").1["what"], "timer");
        assert_eq!(p("add a note buy milk and eggs").1["body"], "buy milk and eggs");
        assert_eq!(p("add eggs to my shopping list"), ("notes.append".into(), json!({ "query": "Shopping list", "text": "eggs" })));
        assert_eq!(p("show my notes").0, "notes.search");
        assert_eq!(p("add Mom 555 0100 to my contacts"), ("contacts.add".into(), json!({ "name": "Mom", "phone": "555 0100" })));
        assert_eq!(p("add dentist tomorrow at 3pm to my calendar").1["text"], "dentist tomorrow at 3pm");
        assert_eq!(p("schedule lunch with Sam friday at noon").0, "calendar.add");
        assert_eq!(p("what's on my calendar tomorrow").1["date"], "tomorrow");
        assert_eq!(p("what's on my calendar").0, "calendar.upcoming");
        assert_eq!(p("add contact Sam Lee +1 555 0100").1, json!({ "name": "Sam Lee", "phone": "+1 555 0100" }));
        assert_eq!(p("what's Sam's number").1["name"], "Sam");
        assert_eq!(p("what's the weather").1, json!({}));
        assert_eq!(p("will it rain in Austin tomorrow").1["place"], "Austin");
        assert_eq!(p("I live in Austin, TX").0, "weather.place");
        assert_eq!(p("find me a chinese restaurant open and call them").1, json!({ "what": "a chinese restaurant open", "open_now": true }));
        assert_eq!(p("nearest pharmacy").1, json!({ "what": "nearest pharmacy" }));
        assert_eq!(p("gas near me").1, json!({ "what": "gas" }));
        assert_eq!(p("find pizza in Tempe that's open").1, json!({ "what": "pizza", "near": "Tempe", "open_now": true }));
        assert_eq!(p("is there a Home Depot near me").1, json!({ "what": "a Home Depot" }));
        assert_eq!(p("find a coffee shop").0, "places.find");
        for not_a_place in ["find my pizza notes", "find contact Sam", "find the budget file", "is there an alarm set", "show me my day"] {
            assert!(!matches!(parse(not_a_place, &not_a_place.to_lowercase()), Some(Step::Call(c)) if c.name == "places.find"), "{not_a_place}");
        }
        assert_eq!(p("search the web for rust phones").1["url"], "rust phones");
        assert_eq!(p("go to pine64.org").0, "browser.open");
        assert_eq!(p("what's in my documents folder").1["path"], "Documents");
        assert_eq!(p("show my documents").0, "writer.list");
        assert_eq!(p("open the spreadsheet Budget").1, json!({ "query": "Budget" }));
        assert_eq!(p("new spreadsheet called Groceries").0, "sheets.new");
        assert_eq!(p("open the pdf Lease agreement"), ("pdf.open".to_string(), json!({ "query": "Lease agreement" })));
        assert_eq!(p("show my PDFs").0, "pdf.list");
        assert_eq!(p("open the presentation Trip"), ("slides.open".to_string(), json!({ "query": "Trip" })));
        assert_eq!(p("show my presentations").0, "slides.list");
        assert_eq!(p("open the document Daffodils").1, json!({ "query": "Daffodils" }));
        assert_eq!(p("new document called Pricing").1["title"], "Pricing");
        assert_eq!(p("remind me to call the bank at 3pm").1, json!({ "time": "3:00pm", "label": "call the bank" }));
        assert_eq!(p("remind me to pay rent tomorrow at 9am").0, "calendar.add");
        assert_eq!(p("good morning").0, "apps.today");
        assert_eq!(p("open telegram"), ("store.launch".into(), json!({ "app": "telegram" })));
        assert_eq!(p("search youtube for pinephone reviews").1, json!({ "app": "youtube", "q": "pinephone reviews" }));
        assert_eq!(p("find coffee shops on maps").1, json!({ "app": "maps", "q": "coffee shops" }));
        assert_eq!(p("message @sam on telegram").1["q"], "@sam");
        assert_eq!(p("call mom on whatsapp").1, json!({ "app": "whatsapp", "q": "mom" }));
        assert_eq!(p("whatsapp Sam Lee").1, json!({ "app": "whatsapp", "q": "Sam Lee" }));
        assert_eq!(p("open whatsapp").0, "store.launch");
        assert_eq!(p("send Mom a whatsapp saying running late").1, json!({ "app": "whatsapp", "q": "Mom", "text": "running late" }));
        assert_eq!(p("tell Sam on WhatsApp that says hi").1["q"], "Sam");
        assert_eq!(p("remove whatsapp"), ("store.remove".into(), json!({ "app": "whatsapp" })));
        assert_eq!(p("translate good morning to spanish").0, "store.run");
        assert_eq!(p("make a folder called Trips"), ("files.mkdir".into(), json!({ "name": "Trips" })));
        assert_eq!(p("play some jazz").1, json!({ "app": "music", "q": "jazz" }));
        assert_eq!(p("wake me up at 6:30 tomorrow").1["time"], "6:30");
        assert_eq!(p("wake me up at 7 tomorrow morning").1["time"], "7am");
        assert_eq!(p("what's 18% tip on 64.50").1["expression"], "18% of 64.50");
        assert_eq!(p("install wikipedia").0, "store.install");
        assert_eq!(p("what apps can I install").0, "store.catalog");
        assert!(parse("how's my battery", "how's my battery").is_none());
        assert!(parse("what's my plan", "what's my plan").is_none());
    }
}
