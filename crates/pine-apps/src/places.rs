//! Places nearby from OpenStreetMap (Overpass, free, no key): "a Chinese
//! restaurant that's open", "the nearest pharmacy", "gas near me". Joy asks
//! with `places.find`; each place comes back with its distance, address,
//! phone number and whether it is open now, so Joy can offer to call it
//! (`phone.dial`) or show the way (`store.run` Maps).
//!
//! Only the search words and a position rounded to about 100 m leave the
//! phone. Nothing is kept.
use crate::net::enc;
use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Found {
    pub name: String,
    pub kind: String,
    /// Straight-line miles from where the search was centred.
    pub miles: f64,
    pub address: String,
    pub phone: String,
    pub website: String,
    /// The opening hours as the map has them ("Mo-Su 11:00-22:00"), or empty.
    pub hours: String,
    /// Open at the time asked about; `None` when the map has no hours or they couldn't be read.
    pub open_now: Option<bool>,
    pub lat: f64,
    pub lon: f64,
}

/// What kind of place the words ask for: OpenStreetMap filters, most specific first.
/// The words left over ("chinese", "24 hour") narrow by cuisine or name.
const KINDS: &[(&[&str], &str)] = &[
    (&["restaurant", "restaurants", "food", "eat", "dinner", "lunch", "takeout", "take out", "takeaway"], "[amenity~\"^(restaurant|fast_food)$\"]"),
    (&["fast food", "drive thru", "drive through"], "[amenity=fast_food]"),
    (&["coffee", "cafe", "café", "coffee shop"], "[amenity=cafe]"),
    (&["bar", "pub", "brewery"], "[amenity~\"^(bar|pub)$\"]"),
    (&["pharmacy", "drugstore", "drug store", "chemist"], "[amenity=pharmacy]"),
    (&["gas", "gas station", "fuel", "petrol"], "[amenity=fuel]"),
    (&["charger", "ev charger", "charging station"], "[amenity=charging_station]"),
    (&["grocery", "groceries", "supermarket", "grocery store"], "[shop~\"^(supermarket|grocery|convenience)$\"]"),
    (&["convenience store", "corner store"], "[shop=convenience]"),
    (&["bank"], "[amenity=bank]"),
    (&["atm", "cash machine"], "[amenity~\"^(atm|bank)$\"]"),
    (&["hospital", "emergency room", "er"], "[amenity=hospital]"),
    (&["urgent care", "clinic", "doctor", "doctors"], "[amenity~\"^(clinic|doctors)$\"]"),
    (&["dentist"], "[amenity=dentist]"),
    (&["vet", "veterinarian", "animal hospital"], "[amenity=veterinary]"),
    (&["hotel", "motel", "place to stay"], "[tourism~\"^(hotel|motel|guest_house)$\"]"),
    (&["post office"], "[amenity=post_office]"),
    (&["library"], "[amenity=library]"),
    (&["police", "police station"], "[amenity=police]"),
    (&["church"], "[amenity=place_of_worship]"),
    (&["park", "playground"], "[leisure~\"^(park|playground)$\"]"),
    (&["gym", "fitness"], "[leisure=fitness_centre]"),
    (&["hardware store", "hardware"], "[shop~\"^(hardware|doityourself)$\"]"),
    (&["bakery"], "[shop=bakery]"),
    (&["barber", "hair salon", "haircut", "hairdresser"], "[shop=hairdresser]"),
    (&["laundromat", "laundry"], "[shop=laundry]"),
    (&["car wash"], "[amenity=car_wash]"),
    (&["mechanic", "auto repair", "car repair", "tire shop"], "[shop~\"^(car_repair|tyres)$\"]"),
    (&["parking"], "[amenity=parking]"),
    (&["movie theater", "movies", "cinema"], "[amenity=cinema]"),
    (&["school"], "[amenity=school]"),
    (&["restroom", "bathroom", "toilet"], "[amenity=toilets]"),
];

/// Food words that are a cuisine, not a kind of place: "pizza near me" is a restaurant with cuisine pizza.
const CUISINES: &[&str] = &["chinese", "mexican", "italian", "thai", "indian", "japanese", "sushi", "pizza", "burger", "burgers", "bbq", "barbecue",
    "vietnamese", "pho", "korean", "greek", "mediterranean", "american", "seafood", "steak", "steakhouse", "chicken", "sandwich", "sandwiches",
    "tacos", "taco", "ramen", "noodle", "noodles", "breakfast", "donut", "donuts", "ice cream", "vegan", "vegetarian", "wings", "french", "cajun", "soul food", "halal", "kosher"];

/// Words that say nothing about the place itself.
const FILLER: &[&str] = &["a", "an", "the", "me", "my", "some", "any", "good", "best", "nearest", "closest", "near", "nearby", "around", "here", "close", "by",
    "open", "now", "right", "that", "is", "that's", "thats", "still", "tonight", "today", "place", "places", "spot", "shop", "store", "find", "for", "to", "in", "and", "please", "24", "hour", "hours"];

#[derive(Debug, PartialEq)]
pub struct Ask { pub filter: String, pub kind: String, pub words: Vec<String> }

/// Turn "a chinese restaurant that's open" into a map filter, a name for the kind, and the narrowing words.
pub fn understand(what: &str) -> Ask {
    let l = what.to_lowercase();
    let l: String = l.chars().map(|c| if c.is_alphanumeric() || c == '\'' || c == ' ' || c == 'é' { c } else { ' ' }).collect();
    let padded = format!(" {} ", l.split_whitespace().collect::<Vec<_>>().join(" "));
    // The longest matching kind wins ("gas station" over "gas", "fast food" over "food").
    let mut best: Option<(&str, &str)> = None;
    for (names, filter) in KINDS {
        for n in *names {
            if padded.contains(&format!(" {n} ")) && best.is_none_or(|(b, _)| n.len() > b.len()) { best = Some((n, filter)) }
        }
    }
    let mut rest = padded.clone();
    if let Some((n, _)) = best { rest = rest.replacen(&format!(" {n} "), " ", 1) }
    let mut cuisine = Vec::new();
    for c in CUISINES {
        if rest.contains(&format!(" {c} ")) { cuisine.push(c.to_string()); rest = rest.replacen(&format!(" {c} "), " ", 1) }
    }
    let words: Vec<String> = rest.split_whitespace().filter(|w| !FILLER.contains(w)).map(String::from).collect();
    let mut filter = match (best, cuisine.is_empty()) {
        (Some((_, f)), _) => f.to_string(),
        // "pizza", "sushi": a place to eat.
        (None, false) => "[amenity~\"^(restaurant|fast_food|cafe)$\"]".to_string(),
        // A name ("Walgreens", "Home Depot"): anything with a name like it.
        (None, true) => String::new(),
    };
    let rx = |ws: &[String]| ws.iter().map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
    if !cuisine.is_empty() {
        // The map writes cuisines singular and with underscores: burger, ice_cream.
        let c: Vec<String> = rx(&cuisine).iter().map(|c| c.trim_end_matches('s').replace(' ', "_").replace("barbecue", "bbq|barbecue").replace("steakhouse", "steak").replace("sandwiche", "sandwich")).collect();
        filter += &format!("[cuisine~\"{}\",i]", c.join("|"));
    }
    let named = rx(&words);
    if !named.is_empty() { filter += &format!("[name~\"{}\",i]", named.join(".*")) }
    if filter.is_empty() { filter = "[name]".into() }
    let kind = best.map(|(n, _)| n.to_string()).unwrap_or_else(|| if cuisine.is_empty() { "place".into() } else { "restaurant".into() });
    Ask { filter, kind, words: cuisine.into_iter().chain(words).collect() }
}

const BASE: &str = if cfg!(feature = "net-tls") { "https://" } else { "http://" };

/// The Overpass question: every matching node, way or relation within `metres`, with its tags and middle point.
pub fn query(filter: &str, lat: f64, lon: f64, metres: u32) -> String {
    // Three decimals is about 100 m: close enough to sort by, and not the owner's doorstep.
    format!("[out:json][timeout:12];nwr(around:{metres},{lat:.3},{lon:.3}){filter}[name];out center tags 60;")
}

/// Places matching `what` around a point, nearest first; `open_only` keeps those known to be open at `when`.
pub fn find(what: &str, lat: f64, lon: f64, open_only: bool, when: Option<chrono::NaiveDateTime>, limit: usize) -> Result<(Vec<Found>, Ask), String> {
    let ask = understand(what);
    let mut found = Vec::new();
    // Town first, then the wider area.
    for metres in [5_000u32, 20_000, 50_000] {
        let url = format!("{BASE}overpass-api.de/api/interpreter?data={}", enc(&query(&ask.filter, lat, lon, metres)));
        let v = crate::net::get_json_slow(&url).map_err(|e| e.replace("Couldn't reach", "Couldn't reach the map service at"))?;
        found = parse(&v, lat, lon, when);
        // "Open" drops the ones known to be closed. Many places have no hours on the map:
        // those stay, after the ones known to be open, and are worded as "hours not listed".
        if open_only {
            found.retain(|f| f.open_now != Some(false));
            found.sort_by_key(|f| f.open_now.is_none());
        }
        if found.len() >= 3.min(limit) { break }
    }
    for f in &mut found { if f.kind.is_empty() { f.kind = ask.kind.clone() } }
    found.truncate(limit);
    Ok((found, ask))
}

/// Overpass's answer as places, nearest first.
pub fn parse(v: &Value, lat: f64, lon: f64, when: Option<chrono::NaiveDateTime>) -> Vec<Found> {
    let mut out: Vec<Found> = v["elements"].as_array().into_iter().flatten().filter_map(|e| {
        let t = &e["tags"];
        let name = t["name"].as_str()?.trim().to_string();
        let (plat, plon) = (e["lat"].as_f64().or(e["center"]["lat"].as_f64())?, e["lon"].as_f64().or(e["center"]["lon"].as_f64())?);
        let tag = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
        let first = |ks: &[&str]| ks.iter().map(|k| tag(k)).find(|x| !x.is_empty()).unwrap_or_default();
        let street = [tag("addr:housenumber"), tag("addr:street")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
        let address = [street, tag("addr:city")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
        let hours = tag("opening_hours");
        Some(Found {
            name, kind: first(&["cuisine", "amenity", "shop", "tourism", "leisure"]).replace([';', '_'], " "),
            miles: miles(lat, lon, plat, plon), address,
            // Several numbers are sometimes listed; the first is the main line.
            phone: first(&["phone", "contact:phone", "contact:mobile"]).split(';').next().unwrap_or("").trim().to_string(),
            website: first(&["website", "contact:website"]),
            open_now: when.and_then(|w| open_at(&hours, w)), hours, lat: plat, lon: plon,
        })
    }).collect();
    out.sort_by(|a, b| a.miles.total_cmp(&b.miles));
    // The same place is sometimes mapped twice (a point and its building).
    out.dedup_by(|b, a| {
        if !(a.name.eq_ignore_ascii_case(&b.name) && (a.miles - b.miles).abs() < 0.06) { return false }
        // Keep the fuller of the two, and anything only the other one has.
        if a.phone.is_empty() && !b.phone.is_empty() { std::mem::swap(a, b) }
        for (x, y) in [(&mut a.address, &b.address), (&mut a.website, &b.website), (&mut a.kind, &b.kind)] { if x.is_empty() { *x = y.clone() } }
        if a.hours.is_empty() { a.hours = b.hours.clone(); a.open_now = b.open_now }
        true
    });
    out
}

/// The time on the phone's own clock, for "open now" near the phone.
pub fn now_local() -> chrono::NaiveDateTime { chrono::Local::now().naive_local() }

pub fn miles(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    3958.8 * 2.0 * a.sqrt().atan2((1.0 - a).sqrt())
}

const DAYS: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

/// One rule's days ("Mo-Fr", "Sa,Su", "Fr-Mo") as seven flags, Monday first. `None`: not a day list.
fn days(spec: &str) -> Option<[bool; 7]> {
    let mut on = [false; 7];
    for part in spec.split(',') {
        let part = part.trim();
        // Public holidays are not known here; a rule only for them is skipped by the caller.
        if part == "ph" || part == "sh" { continue }
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b) = (DAYS.iter().position(|d| *d == a.trim())?, DAYS.iter().position(|d| *d == b.trim())?);
        let mut i = a;
        loop { on[i] = true; if i == b { break } i = (i + 1) % 7 }
    }
    Some(on)
}

/// "11:00-22:00,17:00-02:00" as minute ranges; an end at or before its start runs past midnight. "24:00" is midnight.
fn times(spec: &str) -> Option<Vec<(u32, u32)>> {
    let hm = |s: &str| -> Option<u32> {
        let (h, m) = s.trim().split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h <= 24 && m < 60).then_some(h * 60 + m)
    };
    spec.split(',').map(|r| {
        let r = r.trim().trim_end_matches('+');
        let (a, b) = r.split_once('-')?;
        Some((hm(a)?, hm(b)?))
    }).collect()
}

/// Is a place with these OpenStreetMap opening hours open at `when` (its own local time)?
/// Reads the common forms: "24/7", "Mo-Fr 09:00-17:00; Sa 10:00-14:00; Su off", "11:00-22:00",
/// "Mo-Su 11:00-02:00". Anything else (months, sunrise, week numbers) gives `None`: not known.
pub fn open_at(hours: &str, when: chrono::NaiveDateTime) -> Option<bool> {
    let h = hours.trim().to_lowercase();
    if h.is_empty() { return None }
    if h == "24/7" { return Some(true) }
    // For each weekday, the ranges of the last rule that names it (later rules replace earlier ones).
    let mut week: [Option<Vec<(u32, u32)>>; 7] = Default::default();
    for rule in h.split(';').map(str::trim).filter(|r| !r.is_empty()) {
        let (day_spec, time_spec) = match rule.find(|c: char| c.is_ascii_digit()) {
            Some(i) => (rule[..i].trim(), rule[i..].trim()),
            None => match rule.rsplit_once(' ') { Some((d, t)) => (d.trim(), t.trim()), None => ("", rule) },
        };
        if day_spec.split(',').all(|p| matches!(p.trim(), "ph" | "sh")) && !day_spec.is_empty() { continue }
        let on = if day_spec.is_empty() { [true; 7] } else { days(day_spec.trim_end_matches(':'))? };
        let ranges = match time_spec { "off" | "closed" => vec![], "24/7" => vec![(0, 1440)], t => times(t)? };
        for (i, d) in on.iter().enumerate() { if *d { week[i] = Some(ranges.clone()) } }
    }
    if week.iter().all(Option::is_none) { return None }
    let today = when.weekday().num_days_from_monday() as usize;
    let now = when.hour() * 60 + when.minute();
    let in_today = week[today].as_ref().is_some_and(|rs| rs.iter().any(|&(a, b)| if b > a { now >= a && now < b } else { now >= a }));
    // Yesterday's late hours that run past midnight.
    let in_yesterday = week[(today + 6) % 7].as_ref().is_some_and(|rs| rs.iter().any(|&(a, b)| b <= a && now < b));
    Some(in_today || in_yesterday)
}

/// The phone number as the dialer wants it: digits, with a leading + kept.
pub fn dialable(phone: &str) -> String {
    let p = phone.trim();
    let digits: String = p.chars().filter(char::is_ascii_digit).collect();
    if p.starts_with('+') { format!("+{digits}") } else { digits }
}

/// What Joy gets back from `places.find`.
pub fn answer(found: &[Found], ask: &Ask, near: &str, open_only: bool) -> Value {
    let what = if ask.words.is_empty() { ask.kind.clone() } else { format!("{} {}", ask.words.join(" "), if ask.kind == "place" { "" } else { &ask.kind }).trim().to_string() };
    if found.is_empty() {
        let mut text = format!("I didn't find {} {} {near}.", if open_only { "an open" } else { "a" }, what);
        if open_only { text += " Some places don't list their hours on the map, so one may still be open." }
        return json!({ "text": text, "places": [] });
    }
    let line = |f: &Found| {
        let mut s = format!("{} ({:.1} mi", f.name, f.miles);
        match f.open_now { Some(true) => s += ", open now", Some(false) => s += ", closed now", None if open_only => s += ", hours not listed", None => {} }
        s += ")";
        if !f.address.is_empty() { s += &format!(", {}", f.address) }
        s += &if f.phone.is_empty() { ", no phone number listed".to_string() } else { format!(", {}", f.phone) };
        s
    };
    let text = found.iter().enumerate().map(|(i, f)| format!("{}. {}", i + 1, line(f))).collect::<Vec<_>>().join("\n");
    json!({
        "text": text,
        "places": found.iter().map(|f| json!({
            "name": f.name, "kind": f.kind, "miles": (f.miles * 10.0).round() / 10.0, "address": f.address,
            "phone": f.phone, "dial": dialable(&f.phone), "website": f.website, "hours": f.hours, "open_now": f.open_now,
            "map": format!("{},{}", f.lat, f.lon),
        })).collect::<Vec<_>>(),
        "note": "Distances are straight-line. To call one, use phone.dial with its 'dial' number (the owner is asked first). If the one the owner wants has an empty 'dial' or no hours, never guess: look it up with web.search (its name, the city, 'phone number' or 'hours') and say which site you read it on; failing that, use store.run with app Maps and q set to its name and city, which opens its page with a Call button. For the way there, use store.run with Maps the same way. Hours come from OpenStreetMap and can be missing or out of date; 'open_now' null means not listed, so say that plainly.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, h: u32, m: u32) -> chrono::NaiveDateTime {
        // 2026-12-21 is a Monday.
        chrono::NaiveDate::from_ymd_opt(2026, 12, 20 + day).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn understands_what_is_asked() {
        let a = understand("a Chinese restaurant that's open");
        assert_eq!(a.kind, "restaurant");
        assert_eq!(a.filter, "[amenity~\"^(restaurant|fast_food)$\"][cuisine~\"chinese\",i]");
        assert_eq!(understand("gas station").filter, "[amenity=fuel]");
        assert_eq!(understand("fast food").filter, "[amenity=fast_food]");
        assert_eq!(understand("the nearest pharmacy open now").filter, "[amenity=pharmacy]");
        assert_eq!(understand("pizza").filter, "[amenity~\"^(restaurant|fast_food|cafe)$\"][cuisine~\"pizza\",i]");
        assert_eq!(understand("burgers near me").filter, "[amenity~\"^(restaurant|fast_food|cafe)$\"][cuisine~\"burger\",i]");
        // A name narrows; a bare name searches anything called that.
        assert_eq!(understand("Walgreens pharmacy").filter, "[amenity=pharmacy][name~\"walgreens\",i]");
        assert_eq!(understand("Home Depot").filter, "[name~\"home.*depot\",i]");
        // Nothing a map filter could be broken with.
        assert!(!understand("x\"];node(1);out;[\"y").filter.contains("node("));
    }

    #[test]
    fn the_question_rounds_the_position() {
        let q = query("[amenity=fuel]", 32.879512, -111.757391, 5000);
        assert_eq!(q, "[out:json][timeout:12];nwr(around:5000,32.880,-111.757)[amenity=fuel][name];out center tags 60;");
    }

    #[test]
    fn opening_hours() {
        assert_eq!(open_at("24/7", at(1, 3, 0)), Some(true));
        assert_eq!(open_at("", at(1, 3, 0)), None);
        let h = "Mo-Th 11:00-21:30; Fr,Sa 11:00-22:30; Su off";
        assert_eq!(open_at(h, at(1, 12, 0)), Some(true), "Monday noon");
        assert_eq!(open_at(h, at(1, 21, 45)), Some(false), "Monday after closing");
        assert_eq!(open_at(h, at(5, 22, 0)), Some(true), "Friday late");
        assert_eq!(open_at(h, at(7, 12, 0)), Some(false), "Sunday");
        assert_eq!(open_at("11:00-22:00", at(3, 10, 59)), Some(false));
        assert_eq!(open_at("11:00-22:00", at(3, 11, 0)), Some(true));
        // Two sittings, and hours past midnight.
        assert_eq!(open_at("Mo-Su 11:00-14:30,17:00-02:00", at(2, 15, 0)), Some(false));
        assert_eq!(open_at("Mo-Su 11:00-14:30,17:00-02:00", at(2, 1, 0)), Some(true), "still open from Monday night");
        assert_eq!(open_at("Fr-Sa 18:00-03:00", at(7, 2, 0)), Some(true), "Sunday 2 AM is Saturday's night");
        assert_eq!(open_at("Fr-Sa 18:00-03:00", at(1, 2, 0)), Some(false));
        // A later rule replaces an earlier one; holidays are skipped.
        assert_eq!(open_at("Mo-Su 09:00-17:00; We off; PH off", at(3, 12, 0)), Some(false));
        assert_eq!(open_at("Mo-Fr 08:00-24:00", at(4, 23, 59)), Some(true));
        // Forms this doesn't read are "not known", never a guess.
        assert_eq!(open_at("sunrise-sunset", at(1, 12, 0)), None);
        assert_eq!(open_at("Apr-Oct: Mo-Su 10:00-18:00", at(1, 12, 0)), None);
        assert_eq!(open_at("by appointment", at(1, 12, 0)), None);
    }

    fn sample() -> Value {
        json!({ "elements": [
            { "type": "node", "id": 1, "lat": 32.8850, "lon": -111.7500, "tags": { "name": "Golden Wok", "amenity": "restaurant", "cuisine": "chinese", "phone": "+1 520-555-0134; +1 520-555-0135", "opening_hours": "Mo-Su 11:00-21:00", "addr:housenumber": "1245", "addr:street": "E Florence Blvd", "addr:city": "Casa Grande" } },
            { "type": "way", "id": 2, "center": { "lat": 32.8790, "lon": -111.7570 }, "tags": { "name": "Panda Garden", "amenity": "fast_food", "cuisine": "chinese;asian", "contact:phone": "(520) 555-0188" } },
            { "type": "way", "id": 3, "center": { "lat": 32.8791, "lon": -111.7571 }, "tags": { "name": "panda garden", "building": "yes", "amenity": "fast_food" } },
            { "type": "node", "id": 4, "lat": 32.9, "lon": -111.7, "tags": { "amenity": "restaurant" } }
        ] })
    }

    #[test]
    fn reads_the_map_answer() {
        let f = parse(&sample(), 32.8795, -111.7574, Some(at(1, 22, 0)));
        assert_eq!(f.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Panda Garden", "Golden Wok"], "nearest first, the double and the nameless one dropped");
        assert_eq!(f[0].open_now, None, "no hours on the map");
        assert_eq!(f[0].phone, "(520) 555-0188");
        assert_eq!(f[0].kind, "chinese asian");
        assert_eq!(f[1].open_now, Some(false), "10 PM, closes at 9");
        assert_eq!(f[1].phone, "+1 520-555-0134");
        assert_eq!(f[1].address, "1245 E Florence Blvd, Casa Grande");
        assert!(f[1].miles > 0.4 && f[1].miles < 0.7, "{}", f[1].miles);
        assert_eq!(dialable(&f[1].phone), "+15205550134");
        assert_eq!(dialable(&f[0].phone), "5205550188");
    }

    #[test]
    fn words_the_answer() {
        let ask = understand("chinese restaurant");
        let f = parse(&sample(), 32.8795, -111.7574, Some(at(1, 12, 0)));
        let a = answer(&f, &ask, "near you", false);
        let text = a["text"].as_str().unwrap();
        assert!(text.starts_with("1. Panda Garden (0.0 mi), (520) 555-0188\n2. Golden Wok (0.6 mi, open now), 1245 E Florence Blvd, Casa Grande, +1 520-555-0134"), "{text}");
        // Asked for open ones: a place with no hours on the map says so, and one with no phone says so.
        let mut g = f.clone();
        g[0].phone.clear();
        let open = answer(&g, &ask, "near you", true);
        assert!(open["text"].as_str().unwrap().starts_with("1. Panda Garden (0.0 mi, hours not listed), no phone number listed\n"), "{}", open["text"]);
        assert_eq!(open["places"][0]["dial"], "");
        assert_eq!(a["places"][1]["dial"], "+15205550134");
        let none = answer(&[], &ask, "near Casa Grande", true);
        assert!(none["text"].as_str().unwrap().starts_with("I didn't find an open chinese restaurant near Casa Grande."));
    }
}
