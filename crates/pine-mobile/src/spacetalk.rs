//! Talking to Joy Space: "take me to my Work screen", "move WhatsApp to Travel",
//! "make me a travel screen", "make this screen neon", "change my avatar to a fox".
//! Only the words are read here; `ui.rs` finds the apps and screens and does it.

#[derive(Debug, Clone, PartialEq)]
pub enum Dest { Screen(String), New, Near(String), Here }

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Go(String),
    /// "Where is Calculator?": the view flies to that app and it pulses.
    Find(String),
    Move { app: String, to: Dest },
    /// A new screen (or the one with that name), in a world, with these apps (none: Joy picks).
    Make { name: String, theme: String, apps: Vec<String> },
    /// `None`: the screen the owner is looking at.
    Theme { screen: Option<String>, theme: String },
    Rename { screen: Option<String>, name: String },
    Avatar(String),
    /// Wear something, or take it off (`item` ""): slot "hat", "glasses" or "cape".
    Wear { slot: String, item: String },
    /// Put this screen's apps back on their rings.
    Tidy,
    /// The character dances.
    Dance,
    /// Play with Joy (play.js): "stars", "rps", "copy", or "menu" to choose.
    Play(&'static str),
    /// Fireworks over the screen, with these words ("": none).
    Fireworks(&'static str),
    /// A focus bubble for so many minutes (0 ends it).
    Focus(u32),
    /// The morning show: the character walks you through your day.
    Morning,
    /// A postcard from the character, to send to someone.
    Postcard,
    /// The Memory Garden: show it, or plant a photo in it.
    Garden { plant: bool },
    /// Invite a friend to visit this Joy Space.
    Invite,
    /// Weather inside the space for a minute: "make it snow" ("rain", "storm", "fog", "clear", "cloud").
    Weather(String),
}

/// An outfit by any word for it: ("hat", "santa").
pub fn outfit_word(w: &str) -> Option<(&'static str, &'static str)> {
    let l = w.trim().to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|x| l.contains(x));
    Some(if has(&["gold cape"]) { ("cape", "gold") }
    else if has(&["purple cape", "violet cape"]) { ("cape", "violet") }
    else if has(&["cape"]) { ("cape", "red") }
    else if has(&["santa", "christmas"]) { ("hat", "santa") }
    else if has(&["party"]) { ("hat", "party") }
    else if has(&["top hat"]) { ("hat", "top") }
    else if has(&["crown", "tiara"]) { ("hat", "crown") }
    else if has(&["cap", "baseball"]) { ("hat", "cap") }
    else if has(&["flower"]) { ("hat", "flower") }
    else if has(&["wizard", "witch"]) { ("hat", "wizard") }
    else if has(&["sunglasses", "shades", "star glasses"]) { ("glasses", "shades") }
    else if has(&["heart"]) { ("glasses", "heart") }
    else if has(&["glasses", "specs"]) { ("glasses", "round") }
    else if has(&["hat"]) { ("hat", "party") }
    else { return None })
}

/// A world by any word for it.
pub fn theme_word(w: &str) -> Option<&'static str> {
    Some(match w.trim().to_lowercase().as_str() {
        "galaxy" | "space" | "stars" | "starry" | "purple" | "violet" | "cosmic" => "galaxy",
        "ocean" | "sea" | "water" | "underwater" | "blue" | "beach" | "aqua" => "ocean",
        "forest" | "jungle" | "woods" | "nature" | "green" | "garden" => "forest",
        "sunset" | "sunrise" | "desert" | "orange" | "warm" | "golden" => "sunset",
        "neon" | "cyber" | "arcade" | "retro" | "city" | "synthwave" => "neon",
        "candy" | "pink" | "sweet" | "pastel" | "bubblegum" | "cotton candy" => "candy",
        _ => return None,
    })
}

/// The world a new screen gets from its name ("Travel" is a sunset, "Work" the ocean).
pub fn theme_for(name: &str) -> &'static str {
    let l = name.to_lowercase();
    for (words, theme) in [
        (&["work", "office", "business", "job", "focus", "study", "school"][..], "ocean"),
        (&["play", "game", "fun", "music", "party", "video", "movie", "tv", "watch"][..], "neon"),
        (&["travel", "trip", "vacation", "holiday", "drive", "car", "food"][..], "sunset"),
        (&["health", "fitness", "gym", "run", "nature", "outdoor", "garden", "calm", "sleep"][..], "forest"),
        (&["shop", "kids", "family", "love", "friends", "social", "chat", "photo"][..], "candy"),
    ] {
        if words.iter().any(|w| l.contains(w)) { return theme }
    }
    // Something else: a world of its own, the same one each time for that name.
    let worlds = &crate::home::THEMES[1..];
    worlds[l.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize)) % worlds.len()]
}

/// Apps that belong on a screen with this name: built-in app ids, and words in the names of the phone's apps.
pub fn category(name: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let l = name.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
    if has(&["travel", "trip", "vacation", "holiday", "drive", "car"]) {
        return (vec!["weather", "calendar", "clock"], vec!["maps", "waze", "uber", "lyft", "airbnb", "booking", "expedia", "hotel", "airline", "delta", "united", "southwest", "trip", "kayak", "translate", "transit", "gas"]);
    }
    if has(&["work", "office", "business", "job", "focus"]) {
        return (vec!["calendar", "notes", "files", "writer", "sheets", "slides", "pdf", "contacts", "calc"], vec!["gmail", "outlook", "teams", "slack", "zoom", "drive", "docs", "word", "excel", "mail", "meet", "office", "calendar"]);
    }
    if has(&["study", "school", "class", "learn"]) {
        return (vec!["notes", "calendar", "calc", "writer", "pdf"], vec!["classroom", "duolingo", "khan", "dictionary", "translate", "quizlet", "docs"]);
    }
    if has(&["music", "listen", "audio", "podcast"]) {
        return (vec![], vec!["spotify", "music", "pandora", "soundcloud", "audible", "podcast", "radio", "tunein", "amazon music"]);
    }
    if has(&["play", "game", "fun", "party", "video", "movie", "tv", "watch"]) {
        return (vec!["store"], vec!["game", "youtube", "netflix", "spotify", "tiktok", "hulu", "disney", "twitch", "roblox", "candy", "prime video", "max", "music"]);
    }
    if has(&["social", "friends", "chat", "people"]) {
        return (vec!["contacts"], vec!["whatsapp", "telegram", "facebook", "instagram", "messenger", "snapchat", "twitter", "tiktok", "discord", "reddit", "signal", "threads"]);
    }
    if has(&["create", "make", "design", "art", "craft", "photo"]) {
        return (vec!["create", "writer", "sheets", "slides", "photo", "vector", "layout"], vec!["photos", "gallery", "camera", "canva", "lightroom", "snapseed"]);
    }
    if has(&["health", "fitness", "gym", "run", "sleep", "calm", "workout"]) {
        return (vec!["clock"], vec!["health", "fit", "strava", "fitness", "myfitnesspal", "calm", "headspace", "sleep", "samsung health", "workout"]);
    }
    if has(&["shop", "store", "buy"]) {
        return (vec!["store"], vec!["amazon", "walmart", "target", "ebay", "etsy", "shop", "temu", "costco"]);
    }
    if has(&["money", "bank", "finance", "pay", "budget"]) {
        return (vec!["calc", "sheets"], vec!["bank", "cash", "paypal", "venmo", "wallet", "chase", "zelle", "pay"]);
    }
    if has(&["news", "read", "book"]) {
        return (vec!["pdf"], vec!["news", "kindle", "books", "reddit", "medium", "flipboard"]);
    }
    if has(&["joy", "atom", "ai"]) {
        return (vec!["create", "store", "plan"], vec![]);
    }
    (vec![], vec![])
}

fn strip<'a>(t: &'a str, starts: &[&str]) -> Option<&'a str> {
    let l = t.to_lowercase();
    starts.iter().find(|s| l.starts_with(*s)).map(|s| t[s.len()..].trim())
}

fn tidy(t: &str) -> String {
    let mut w = t.trim().trim_end_matches(['.', '!', '?']).trim().to_string();
    for p in ["the ", "my ", "a ", "an "] { if w.to_lowercase().starts_with(p) { w = w[p.len()..].to_string() } }
    for s in [" app"] { if w.to_lowercase().ends_with(s) { w.truncate(w.len() - s.len()) } }
    w.trim().to_string()
}

/// "my Work screen" -> "Work"; anything not naming a screen -> None.
fn screen_words(t: &str) -> Option<String> {
    let w = tidy(t);
    let l = w.to_lowercase();
    if matches!(l.as_str(), "home" | "home screen" | "the home screen" | "my home screen") { return Some("Home".into()) }
    if let Some(n) = l.strip_prefix("screen ").or(l.strip_prefix("page ")) { if n.split_whitespace().count() == 1 { return Some(w) } }
    if let Some(n) = l.strip_suffix(" screen") { if matches!(n, "first" | "second" | "third" | "fourth" | "fifth" | "next") { return Some(n.into()) } }
    for s in [" screen", " page", " space"] {
        if let Some(i) = l.rfind(s).filter(|i| i + s.len() == l.len()) { let n = tidy(&w[..i]); if !n.is_empty() { return Some(n) } }
    }
    None
}

fn name_case(s: &str) -> String {
    s.split_whitespace().map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}

pub fn parse(text: &str) -> Option<Cmd> {
    let t = text.trim();
    let t = if t.to_lowercase().starts_with("hey joy") { &t[7..] } else { t };
    let t = t.trim_start_matches(|c: char| c == ',' || c.is_whitespace()).trim_end_matches(['.', '!', '?']).trim();
    let l = t.to_lowercase();
    let t = t.trim();

    // The avatar.
    if l.contains("avatar") || l.contains("character") {
        if let Some(i) = l.rfind(" to ").or_else(|| l.rfind(" into ")) {
            let what = tidy(&t[i + 4..]);
            if !what.is_empty() && !l[..i].contains("screen") { return Some(Cmd::Avatar(what)) }
        }
    }
    if let Some(rest) = strip(t, &["be a ", "be an ", "turn into a ", "turn into an ", "turn yourself into a ", "turn yourself into an "]) {
        return Some(Cmd::Avatar(tidy(rest)));
    }

    if (l.contains("postcard") || l.contains("post card")) && ["make", "send", "create", "write", "do"].iter().any(|v| l.contains(v)) { return Some(Cmd::Postcard) }
    if l.contains("garden") || l.contains("memory garden") {
        if ["plant", "add", "put"].iter().any(|v| l.contains(v)) { return Some(Cmd::Garden { plant: true }) }
        if ["show", "open", "see", "go to", "take me", "my garden", "memory garden"].iter().any(|v| l.contains(v)) { return Some(Cmd::Garden { plant: false }) }
    }
    if (l.contains("invite") || l.contains("share my space") || l.contains("share my joy space")) && (l.contains("space") || l.contains("visit") || l.contains("friend")) { return Some(Cmd::Invite) }
    if matches!(l.as_str(), "morning show" | "do the morning show" | "start the morning show" | "show me my morning" | "play the morning show") { return Some(Cmd::Morning) }
    if matches!(l.as_str(), "stop focus" | "end focus" | "stop focusing" | "focus off" | "end the focus bubble" | "i'm done focusing" | "im done focusing" | "turn off focus") { return Some(Cmd::Focus(0)) }
    if l.starts_with("focus") || l.starts_with("start focus") || l.starts_with("help me focus") || l.starts_with("start a focus") || l == "focus mode" || l.starts_with("put me in a focus") {
        let words: Vec<&str> = l.split_whitespace().collect();
        let mut min = words.iter().find_map(|w| w.parse::<u32>().ok()).unwrap_or(25);
        if l.contains("hour") { min = if words.iter().any(|w| w.parse::<u32>().is_ok()) { min * 60 } else { 60 } }
        if l.contains("half an hour") { min = 30 }
        return Some(Cmd::Focus(min.clamp(1, 240)));
    }
    if matches!(l.trim_end_matches(['!', '.']), "dance" | "dance for me" | "do a dance" | "show me a dance" | "dance party" | "let's dance" | "lets dance" | "do a little dance" | "show me your moves") { return Some(Cmd::Dance) }
    // Games: "play a game", "rock paper scissors", "I'm bored". ("Play" and a song stays music.)
    {
        let mut g = l.trim_end_matches(['!', '.', ' ']).replace('’', "'");
        for p in ["can we ", "can you ", "could we ", "i want to ", "i wanna ", "let's ", "lets ", "please "] { if let Some(r) = g.strip_prefix(p) { g = r.to_string() } }
        let g = g.trim_end_matches(" please").trim_end_matches(" with me").trim_end_matches(" with you");
        let name = g.strip_prefix("play ").unwrap_or(g).replace([',', '-'], " ");
        match name.split_whitespace().collect::<Vec<_>>().join(" ").as_str() {
            "star catch" | "catch the stars" | "catch stars" => return Some(Cmd::Play("stars")),
            "rock paper scissors" | "paper rock scissors" | "rock paper and scissors" => return Some(Cmd::Play("rps")),
            "copy joy" | "a memory game" | "memory game" | "the memory game" => return Some(Cmd::Play("copy")),
            _ => {}
        }
        if matches!(g, "play" | "play a game" | "play games" | "play some games" | "play something fun" | "play another game" | "play a different game" | "games" | "i'm bored" | "im bored" | "i am bored" | "entertain me" | "show me the games" | "what games do you have") { return Some(Cmd::Play("menu")) }
        if matches!(g, "fireworks" | "show me fireworks" | "show me some fireworks" | "set off fireworks" | "set off some fireworks" | "light fireworks" | "launch fireworks" | "make fireworks" | "do fireworks") { return Some(Cmd::Fireworks("")) }
        if matches!(g, "happy new year" | "happy new year joy" | "happy new year, joy" | "happy new years") { return Some(Cmd::Fireworks("Happy New Year!")) }
    }
    // Weather in the space: "make it snow", "let it rain", "make it sunny".
    if let Some(rest) = strip(t, &["make it ", "let it ", "can you make it "]) {
        let w = rest.trim().trim_end_matches(['!', '.']).to_lowercase();
        let k = match w.as_str() {
            "snow" | "snowy" | "snow in here" => "snow", "rain" | "rainy" | "rain in here" | "pour" => "rain",
            "storm" | "stormy" | "thunder" | "thunderstorm" => "storm", "foggy" | "fog" | "misty" => "fog",
            "sunny" | "sunshine" | "shine" | "clear" => "clear", "cloudy" | "cloud" => "cloud", _ => "",
        };
        if !k.is_empty() { return Some(Cmd::Weather(k.into())) }
    }
    // Clothes: "put on a santa hat", "wear sunglasses", "take off the hat", "dress up in a cape".
    if let Some(rest) = strip(t, &["take off ", "remove the ", "remove your ", "lose the "]) {
        let r = rest.to_lowercase();
        for slot in ["hat", "glasses", "cape"] { if r.contains(slot) || (slot == "glasses" && (r.contains("shades") || r.contains("sunglasses"))) { return Some(Cmd::Wear { slot: slot.into(), item: String::new() }) } }
    }
    if let Some(rest) = strip(t, &["put on ", "wear ", "dress up in ", "dress up as ", "dress in ", "try on ", "give yourself "]) {
        if let Some((slot, item)) = outfit_word(rest) { return Some(Cmd::Wear { slot: slot.into(), item: item.into() }) }
    }
    if matches!(l.as_str(), "tidy up" | "tidy this screen" | "tidy up this screen" | "clean up" | "clean up this screen" | "tidy" | "organize this screen" | "tidy my screen") { return Some(Cmd::Tidy) }

    // "Where is Calculator?" (an app that isn't found is left for Joy to answer as usual).
    {
        let q = t.trim_end_matches(['?', '.', '!']).trim();
        if let Some(rest) = strip(q, &["where is ", "where's ", "wheres ", "where did i put ", "where did you put ", "where are ", "find me ", "find ", "locate ", "show me where "]) {
            let mut app = tidy(rest);
            for s in [" is", " at", " went", " go", " gone"] { if app.to_lowercase().ends_with(s) { app.truncate(app.len() - s.len()) } }
            let app = tidy(&app);
            if !app.is_empty() && app.split_whitespace().count() <= 3 { return Some(Cmd::Find(app)) }
        }
    }

    // Going somewhere.
    if matches!(l.as_str(), "go home" | "go to home" | "home screen" | "go to the home screen" | "go to my home screen") { return Some(Cmd::Go("Home".into())) }
    if let Some(rest) = strip(t, &["take me to ", "go to ", "switch to ", "jump to ", "show me ", "open ", "show "]) {
        if let Some(s) = screen_words(rest) { return Some(Cmd::Go(s)) }
    }

    // Making a screen: "make me a travel screen (with Maps and Weather)".
    if let Some(rest) = strip(t, &["make me ", "make ", "create ", "build me ", "build ", "set up ", "give me ", "add ", "i want ", "i need "]) {
        let (head, with) = match rest.to_lowercase().find(" with ") { Some(i) => (&rest[..i], Some(&rest[i + 6..])), None => (rest, None) };
        let mut h = head.trim().to_string();
        for p in ["a new ", "an new ", "new ", "a ", "an ", "my ", "me a ", "me an "] { if h.to_lowercase().starts_with(p) { h = h[p.len()..].to_string() } }
        if let Some(name) = screen_words(&h).filter(|n| !n.eq_ignore_ascii_case("home") && !n.eq_ignore_ascii_case("this")) {
            // A world word in the name is the world: "a neon play screen".
            let mut theme = String::new();
            let words: Vec<&str> = name.split_whitespace().filter(|w| match theme_word(w) { Some(th) if theme.is_empty() => { theme = th.into(); false } _ => true }).collect();
            let mut name = name_case(&words.join(" "));
            for s in [" Themed", " Theme", "-themed"] { if name.ends_with(s) { name.truncate(name.len() - s.len()) } }
            if name.is_empty() { name = name_case(&theme) }
            let apps = with.map(|w| w.split([',', '&']).flat_map(|p| p.split(" and ")).map(tidy).filter(|a| !a.is_empty()).collect()).unwrap_or_default();
            if theme.is_empty() { theme = theme_for(&name).into() }
            return Some(Cmd::Make { name: name.chars().take(20).collect(), theme, apps });
        }
    }

    // A world for a screen: "make this screen neon", "change my work screen to ocean", "make it candy".
    for (pre, mid) in [("make ", " "), ("turn ", " "), ("change ", " to "), ("switch ", " to "), ("paint ", " ")] {
        if let Some(rest) = strip(t, &[pre]) {
            let rl = rest.to_lowercase();
            for (i, _) in rl.match_indices(mid) {
                let (who, what) = (&rest[..i], rest[i + mid.len()..].trim().trim_start_matches("into ").trim_start_matches("a ").trim_start_matches("an "));
                let what = what.trim_end_matches(" theme").trim_end_matches(" world").trim_end_matches(" themed");
                if let Some(theme) = theme_word(what) {
                    let wl = who.trim().to_lowercase();
                    let screen = if matches!(wl.as_str(), "it" | "this" | "this screen" | "the screen" | "this space" | "here") { Some(None) } else { screen_words(who).map(Some) };
                    if let Some(screen) = screen { return Some(Cmd::Theme { screen, theme: theme.into() }) }
                }
            }
        }
    }

    // A name for a screen: "rename this screen to Work", "call my second screen Games".
    if let Some(rest) = strip(t, &["rename ", "call ", "name "]) {
        let rl = rest.to_lowercase();
        let which = |who: &str| { let wl = who.trim().to_lowercase(); if matches!(wl.as_str(), "this" | "this screen" | "it" | "the screen") { Some(None) } else { screen_words(who).map(Some) } };
        // "... to Name", or the longest screen words then the name ("call screen 2 Music").
        let split = match rl.rfind(" to ") {
            Some(i) => which(&rest[..i]).map(|s| (s, &rest[i + 4..])),
            None => rl.match_indices(' ').filter_map(|(i, _)| which(&rest[..i]).map(|s| (s, &rest[i + 1..]))).last(),
        };
        if let Some((screen, name)) = split {
            let name = tidy(name);
            if !name.is_empty() { return Some(Cmd::Rename { screen, name: name_case(&name).chars().take(20).collect() }) }
        }
    }

    // Moving an app.
    if let Some(rest) = strip(t, &["move ", "put ", "place ", "send ", "drag ", "bring "]) {
        let rl = rest.to_lowercase();
        for near in [" next to ", " near ", " beside ", " by "] {
            if let Some(i) = rl.find(near) {
                let (app, other) = (tidy(&rest[..i]), tidy(&rest[i + near.len()..]));
                if !app.is_empty() && !other.is_empty() { return Some(Cmd::Move { app, to: Dest::Near(other) }) }
            }
        }
        if let Some(i) = rl.rfind(" here").filter(|i| i + 5 == rl.len()) { let app = tidy(&rest[..i]); if !app.is_empty() { return Some(Cmd::Move { app, to: Dest::Here }) } }
        for to in [" to ", " onto ", " on ", " into "] {
            if let Some(i) = rl.rfind(to) {
                let (app, place) = (tidy(&rest[..i]), &rest[i + to.len()..]);
                let pl = place.trim().to_lowercase();
                if pl.ends_with("new screen") || pl == "a new page" { if !app.is_empty() { return Some(Cmd::Move { app, to: Dest::New }) } }
                if let (Some(s), false) = (screen_words(place), app.is_empty()) { return Some(Cmd::Move { app, to: Dest::Screen(s) }) }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_space_talk() {
        assert_eq!(parse("Take me to my Work screen"), Some(Cmd::Go("Work".into())));
        assert_eq!(parse("go home"), Some(Cmd::Go("Home".into())));
        assert_eq!(parse("Where is Calculator?"), Some(Cmd::Find("Calculator".into())));
        assert_eq!(parse("where's my notes app"), Some(Cmd::Find("notes".into())));
        assert_eq!(parse("where did I put the clock?"), Some(Cmd::Find("clock".into())));
        assert_eq!(parse("show me where WhatsApp is"), Some(Cmd::Find("WhatsApp".into())));
        assert_eq!(parse("find Telegram"), Some(Cmd::Find("Telegram".into())));
        assert_eq!(parse("where is the nearest pharmacy that is open now"), None);
        assert_eq!(parse("take me home"), None, "directions, not the home screen");
        assert_eq!(parse("open screen 2"), Some(Cmd::Go("screen 2".into())));
        assert_eq!(parse("open Weather"), None);
        assert_eq!(parse("move WhatsApp to my Travel screen"), Some(Cmd::Move { app: "WhatsApp".into(), to: Dest::Screen("Travel".into()) }));
        assert_eq!(parse("put the calculator next to Notes"), Some(Cmd::Move { app: "calculator".into(), to: Dest::Near("Notes".into()) }));
        assert_eq!(parse("move clock to a new screen"), Some(Cmd::Move { app: "clock".into(), to: Dest::New }));
        assert_eq!(parse("move clock home screen"), None);
        assert_eq!(parse("move Files to Home"), Some(Cmd::Move { app: "Files".into(), to: Dest::Screen("Home".into()) }));
        assert_eq!(parse("bring Maps here"), Some(Cmd::Move { app: "Maps".into(), to: Dest::Here }));
        assert_eq!(parse("move my meeting to 3pm"), None, "that's for ATOM");
        assert_eq!(parse("Hey Joy, make me a travel screen"), Some(Cmd::Make { name: "Travel".into(), theme: "sunset".into(), apps: vec![] }));
        assert_eq!(parse("create a neon games screen with Roblox, YouTube and Spotify"), Some(Cmd::Make { name: "Games".into(), theme: "neon".into(), apps: vec!["Roblox".into(), "YouTube".into(), "Spotify".into()] }));
        assert_eq!(parse("make a work screen"), Some(Cmd::Make { name: "Work".into(), theme: "ocean".into(), apps: vec![] }));
        assert_eq!(parse("make this screen neon"), Some(Cmd::Theme { screen: None, theme: "neon".into() }));
        assert_eq!(parse("make it an ocean"), Some(Cmd::Theme { screen: None, theme: "ocean".into() }));
        assert_eq!(parse("change my work screen to forest"), Some(Cmd::Theme { screen: Some("work".into()), theme: "forest".into() }));
        assert_eq!(parse("make a note"), None);
        assert_eq!(parse("rename this screen to games"), Some(Cmd::Rename { screen: None, name: "Games".into() }));
        assert_eq!(parse("call screen 2 Music"), Some(Cmd::Rename { screen: Some("screen 2".into()), name: "Music".into() }));
        assert_eq!(parse("change my avatar to a fox"), Some(Cmd::Avatar("fox".into())));
        assert_eq!(parse("be a cat"), Some(Cmd::Avatar("cat".into())));
        assert_eq!(parse("put on a santa hat"), Some(Cmd::Wear { slot: "hat".into(), item: "santa".into() }));
        assert_eq!(parse("wear sunglasses"), Some(Cmd::Wear { slot: "glasses".into(), item: "shades".into() }));
        assert_eq!(parse("take off the hat"), Some(Cmd::Wear { slot: "hat".into(), item: String::new() }));
        assert_eq!(parse("dress up in a gold cape"), Some(Cmd::Wear { slot: "cape".into(), item: "gold".into() }));
        assert_eq!(parse("tidy up"), Some(Cmd::Tidy));
        assert_eq!(parse("Dance for me!"), Some(Cmd::Dance));
        for t in ["play a game with me", "Let's play a game!", "I'm bored.", "I’m bored", "hey joy, can we play a game?"] { assert_eq!(parse(t), Some(Cmd::Play("menu")), "{t}") }
        assert_eq!(parse("play rock, paper, scissors with me"), Some(Cmd::Play("rps")));
        assert_eq!(parse("Let's play Star Catch"), Some(Cmd::Play("stars")));
        assert_eq!(parse("show me some fireworks"), Some(Cmd::Fireworks("")));
        assert_eq!(parse("Happy New Year, Joy!"), Some(Cmd::Fireworks("Happy New Year!")));
        for t in ["play Firework by Katy Perry", "play Wicked Game", "play the Game of Thrones theme", "text Sam happy new year"] { assert_eq!(parse(t), None, "{t}") }
        assert_eq!(parse("focus for 45 minutes"), Some(Cmd::Focus(45)));
        assert_eq!(parse("help me focus"), Some(Cmd::Focus(25)));
        assert_eq!(parse("focus for an hour"), Some(Cmd::Focus(60)));
        assert_eq!(parse("stop focus"), Some(Cmd::Focus(0)));
        assert_eq!(parse("morning show"), Some(Cmd::Morning));
        assert_eq!(parse("make a postcard"), Some(Cmd::Postcard));
        assert_eq!(parse("plant a photo in my garden"), Some(Cmd::Garden { plant: true }));
        assert_eq!(parse("show me my memory garden"), Some(Cmd::Garden { plant: false }));
        assert_eq!(parse("invite a friend to visit my space"), Some(Cmd::Invite));
        assert_eq!(parse("make it snow"), Some(Cmd::Weather("snow".into())));
        assert_eq!(parse("let it rain!"), Some(Cmd::Weather("rain".into())));
        assert_eq!(parse("make it an ocean"), Some(Cmd::Theme { screen: None, theme: "ocean".into() }));
        assert_eq!(theme_for("Recipes"), theme_for("recipes"));
        assert!(category("Travel").1.contains(&"maps"));
    }
}
