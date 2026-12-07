//! Plain-English times, dates and durations: "7:30pm", "noon", "tomorrow",
//! "next friday", "Dec 3", "in 3 days", "1h 30m", "half an hour".
use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn clean(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '/' && c != '-').to_lowercase()
}

fn ordinal(w: &str) -> Option<u32> {
    let w = w.trim_end_matches(|c: char| c.is_alphabetic());
    w.parse().ok().filter(|d| (1..=31).contains(d))
}

fn month(w: &str) -> Option<u32> {
    if w.len() < 3 { return None }
    MONTHS.iter().position(|m| w.starts_with(m)).map(|i| i as u32 + 1)
}

fn weekday(w: &str) -> Option<Weekday> {
    if w.len() < 3 { return None }
    let w = w.trim_end_matches('s'); // "fridays"
    DAYS.iter().position(|d| w.starts_with(d)).map(|i| Weekday::try_from(i as u8).unwrap())
}

/// "7", "7am", "7:30", "7:30 pm" (pass "pm" as `next`), "19:05", "noon", "midnight".
/// Returns the time and how many words it used.
pub fn time_at(words: &[String]) -> Option<(NaiveTime, usize)> {
    let w = words.first()?;
    match w.as_str() {
        "noon" | "midday" => return Some((NaiveTime::from_hms_opt(12, 0, 0)?, 1)),
        "midnight" => return Some((NaiveTime::from_hms_opt(0, 0, 0)?, 1)),
        _ => {}
    }
    let (num, mut suffix) = match w.find(|c: char| c.is_alphabetic()) {
        Some(i) => (&w[..i], w[i..].to_string()),
        None => (w.as_str(), String::new()),
    };
    let mut used = 1;
    if suffix.is_empty() {
        if let Some(n) = words.get(1) {
            if ["am", "pm", "a.m.", "p.m.", "a", "p"].contains(&n.as_str()) { suffix = n.clone(); used = 2 }
        }
    }
    let (h, m) = match num.split_once(':').or_else(|| num.split_once('.')) {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (num.parse::<u32>().ok()?, 0),
    };
    if num.is_empty() || m > 59 { return None }
    let pm = suffix.starts_with('p');
    let am = suffix.starts_with('a');
    if !suffix.is_empty() && !pm && !am { return None }
    let h = match (am, pm) {
        (true, _) if h == 12 => 0,
        (_, true) if h < 12 => h + 12,
        _ => h,
    };
    // A bare number only counts as a time if it looks like one.
    if suffix.is_empty() && !num.contains(':') && !num.contains('.') && h > 12 { return None }
    NaiveTime::from_hms_opt(h, m, 0).map(|t| (t, used))
}

pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let words: Vec<String> = s.split_whitespace().map(clean).filter(|w| !w.is_empty()).collect();
    time_at(&words).filter(|(_, n)| *n == words.len()).map(|(t, _)| t)
}

/// A date at the start of `words`, and how many words it used.
pub fn date_at(words: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let w = words.first()?.as_str();
    let next = words.get(1).map(String::as_str).unwrap_or("");
    match w {
        "today" | "tonight" => return Some((today, 1)),
        "tomorrow" | "tmrw" | "tmr" => return Some((today + Duration::days(1), 1)),
        "yesterday" => return Some((today - Duration::days(1), 1)),
        "next" | "this" | "on" => {
            if let Some(d) = weekday(next) {
                let mut ahead = (d.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
                if ahead == 0 { ahead = 7 }
                return Some((today + Duration::days(ahead), 2));
            }
            if w == "next" && next == "week" { return Some((today + Duration::days(7), 2)) }
            if w == "on" { return date_at(&words[1..], today).map(|(d, n)| (d, n + 1)) }
            return None;
        }
        "in" => {
            let n: i64 = match next { "a" | "one" => 1, "two" => 2, "three" => 3, x => x.parse().ok()? };
            let unit = words.get(2)?;
            let days = if unit.starts_with("day") { n } else if unit.starts_with("week") { n * 7 } else { return None };
            return Some((today + Duration::days(days), 3));
        }
        _ => {}
    }
    if let Some(d) = weekday(w) {
        let mut ahead = (d.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
        if ahead == 0 { ahead = 7 }
        return Some((today + Duration::days(ahead), 1));
    }
    if let Ok(d) = NaiveDate::parse_from_str(w, "%Y-%m-%d") { return Some((d, 1)) }
    // 12/3 or 12/3/2026 (month first, as in the US).
    let parts: Vec<&str> = w.split('/').collect();
    if parts.len() >= 2 && parts.len() <= 3 {
        let (m, d) = (parts[0].parse().ok()?, parts[1].parse().ok()?);
        let y = parts.get(2).and_then(|y| y.parse::<i32>().ok()).map(|y| if y < 100 { y + 2000 } else { y });
        return future_date(today, y, m, d).map(|d| (d, 1));
    }
    // "dec 3", "december 3rd", "dec 3 2027"
    if let Some(m) = month(w) {
        let d = ordinal(next)?;
        let y = words.get(2).and_then(|y| y.parse::<i32>().ok()).filter(|y| *y > 1900);
        return future_date(today, y, m, d).map(|x| (x, if y.is_some() { 3 } else { 2 }));
    }
    // "3 december", "3rd of december"
    if let Some(d) = ordinal(w) {
        let (mw, n) = if next == "of" { (words.get(2)?.as_str(), 3) } else { (next, 2) };
        let m = month(mw)?;
        return future_date(today, None, m, d).map(|x| (x, n));
    }
    None
}

/// The date with this month and day, this year or next if it has passed.
fn future_date(today: NaiveDate, year: Option<i32>, m: u32, d: u32) -> Option<NaiveDate> {
    if let Some(y) = year { return NaiveDate::from_ymd_opt(y, m, d) }
    let this = NaiveDate::from_ymd_opt(today.year(), m, d)?;
    if this < today { NaiveDate::from_ymd_opt(today.year() + 1, m, d) } else { Some(this) }
}

pub fn parse_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let words: Vec<String> = s.split_whitespace().map(clean).filter(|w| !w.is_empty()).collect();
    date_at(&words, today).filter(|(_, n)| *n == words.len()).map(|(d, _)| d)
}

/// Pull a date and a time out of free text; what's left is the title.
/// "dentist tomorrow at 3pm" -> (tomorrow, 15:00, "dentist").
pub fn split_when(text: &str, today: NaiveDate) -> (Option<NaiveDate>, Option<NaiveTime>, String) {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| clean(w)).collect();
    let (mut date, mut time) = (None, None);
    let mut keep = vec![true; raw.len()];
    let mut i = 0;
    while i < words.len() {
        if date.is_none() {
            if let Some((d, n)) = date_at(&words[i..], today) {
                date = Some(d);
                keep[i..i + n].iter_mut().for_each(|k| *k = false);
                i += n;
                continue;
            }
        }
        if time.is_none() {
            let at = matches!(words[i].as_str(), "at" | "@");
            let start = if at { i + 1 } else { i };
            if start < words.len() {
                // Bare numbers only count as times after "at".
                let w = &words[start];
                let timey = at || w.contains(':') || w.ends_with("am") || w.ends_with("pm") || w == "noon" || w == "midnight"
                    || words.get(start + 1).is_some_and(|n| n == "am" || n == "pm");
                if timey {
                    if let Some((t, n)) = time_at(&words[start..]) {
                        time = Some(t);
                        keep[i..start + n].iter_mut().for_each(|k| *k = false);
                        i = start + n;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    let mut title: Vec<&str> = raw.iter().zip(&keep).filter(|(_, k)| **k).map(|(w, _)| *w).collect();
    // Drop dangling joiners ("lunch with Sam on" -> "lunch with Sam").
    while title.last().is_some_and(|w| ["at", "on", "for", "from", "by", ","].contains(&w.to_lowercase().as_str())) { title.pop(); }
    while title.first().is_some_and(|w| ["at", "on", "for"].contains(&w.to_lowercase().as_str())) { title.remove(0); }
    (date, time, title.join(" ").trim_matches(|c: char| c == ',' || c == '.').trim().to_string())
}

/// "5 minutes", "1h 30m", "90 seconds", "an hour", "half an hour", "1:30" (m:ss), "10" (minutes).
pub fn parse_duration(s: &str) -> Option<u64> {
    let s = s.to_lowercase().replace("half an hour", "30 minutes").replace("half a minute", "30 seconds")
        .replace("an hour and a half", "90 minutes").replace("a quarter hour", "15 minutes");
    let s = s.trim().trim_start_matches("for ").trim();
    if let Some((m, sec)) = s.split_once(':') {
        if let (Ok(m), Ok(sec)) = (m.trim().parse::<u64>(), sec.trim().parse::<u64>()) { return Some(m * 60 + sec) }
    }
    if let Ok(n) = s.parse::<f64>() { return Some((n * 60.0).round() as u64) }
    // Split "1h30m" into "1 h 30 m".
    let mut spaced = String::new();
    let mut prev_digit = None;
    for c in s.chars() {
        let d = c.is_ascii_digit() || c == '.';
        if prev_digit.is_some_and(|p| p != d) && c != ' ' { spaced.push(' ') }
        spaced.push(c);
        prev_digit = if c == ' ' { None } else { Some(d) };
    }
    let mut total = 0f64;
    let mut num: Option<f64> = None;
    let mut found = false;
    for w in spaced.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()) {
        let n = match w { "a" | "an" | "one" => Some(1.0), "two" => Some(2.0), "three" => Some(3.0), "five" => Some(5.0), "ten" => Some(10.0), "fifteen" => Some(15.0), "twenty" => Some(20.0), "thirty" => Some(30.0), x => x.parse().ok() };
        if let Some(n) = n { num = Some(n); continue }
        let unit = if w.starts_with('h') { 3600.0 } else if w.starts_with("mi") || w == "m" { 60.0 } else if w.starts_with('s') { 1.0 } else { continue };
        if let Some(n) = num.take() { total += n * unit; found = true }
    }
    (found && total > 0.0).then_some(total.round() as u64)
}

/// "5 min", "1 h 30 min", "45 s".
pub fn say_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let mut out = Vec::new();
    if h > 0 { out.push(format!("{h} h")) }
    if m > 0 { out.push(format!("{m} min")) }
    if s > 0 || out.is_empty() { out.push(format!("{s} s")) }
    out.join(" ")
}

/// "7:30 AM"
pub fn say_time(t: NaiveTime) -> String { t.format("%-I:%M %p").to_string() }

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }
    fn t(h: u32, m: u32) -> NaiveTime { NaiveTime::from_hms_opt(h, m, 0).unwrap() }

    #[test]
    fn times() {
        assert_eq!(parse_time("7am"), Some(t(7, 0)));
        assert_eq!(parse_time("7:30 pm"), Some(t(19, 30)));
        assert_eq!(parse_time("12am"), Some(t(0, 0)));
        assert_eq!(parse_time("19:05"), Some(t(19, 5)));
        assert_eq!(parse_time("noon"), Some(t(12, 0)));
        assert_eq!(parse_time("6"), Some(t(6, 0)));
        assert_eq!(parse_time("banana"), None);
    }

    #[test]
    fn dates() {
        let today = d("2026-11-25"); // a Wednesday
        assert_eq!(parse_date("tomorrow", today), Some(d("2026-11-26")));
        assert_eq!(parse_date("friday", today), Some(d("2026-11-27")));
        assert_eq!(parse_date("next wednesday", today), Some(d("2026-12-02")));
        assert_eq!(parse_date("Dec 3rd", today), Some(d("2026-12-03")));
        assert_eq!(parse_date("3 january", today), Some(d("2027-01-03")));
        assert_eq!(parse_date("12/24", today), Some(d("2026-12-24")));
        assert_eq!(parse_date("in 3 days", today), Some(d("2026-11-28")));
        assert_eq!(parse_date("2027-02-01", today), Some(d("2027-02-01")));
    }

    #[test]
    fn free_text() {
        let today = d("2026-11-25");
        assert_eq!(split_when("dentist tomorrow at 3pm", today), (Some(d("2026-11-26")), Some(t(15, 0)), "dentist".into()));
        assert_eq!(split_when("Lunch with Sam on friday at noon", today), (Some(d("2026-11-27")), Some(t(12, 0)), "Lunch with Sam".into()));
        assert_eq!(split_when("call the bank at 9", today), (None, Some(t(9, 0)), "call the bank".into()));
        assert_eq!(split_when("buy 3 apples", today), (None, None, "buy 3 apples".into()));
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("5 minutes"), Some(300));
        assert_eq!(parse_duration("1h 30m"), Some(5400));
        assert_eq!(parse_duration("1h30m"), Some(5400));
        assert_eq!(parse_duration("90 seconds"), Some(90));
        assert_eq!(parse_duration("an hour"), Some(3600));
        assert_eq!(parse_duration("half an hour"), Some(1800));
        assert_eq!(parse_duration("2:30"), Some(150));
        assert_eq!(parse_duration("10"), Some(600));
        assert_eq!(parse_duration("soon"), None);
        assert_eq!(say_duration(5400), "1 h 30 min");
    }
}
