//! Weather from Open-Meteo (free, no key): now, the next hours, seven days.
//! The forecast is cached; the screen never waits on the network except
//! when it's opened or refreshed.
use crate::{arg_str, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Place { pub name: String, #[serde(default)] pub region: String, pub lat: f64, pub lon: f64 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Forecast {
    /// °C, km/h, %.
    pub temp: f64, pub feels: f64, pub code: u32, pub wind: f64, pub humidity: f64, pub is_day: bool,
    pub hours: Vec<(String, f64, u32)>,
    pub days: Vec<(String, u32, f64, f64, f64)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Weather {
    pub place: Option<Place>,
    #[serde(default)] pub celsius: bool,
    #[serde(default)] pub cache: Option<Forecast>,
    #[serde(default)] pub fetched: i64,
    #[serde(skip)] error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HourCell { pub label: String, pub temp: String, pub icon: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DayRow { pub label: String, pub icon: String, pub summary: String, pub hi: String, pub lo: String, pub rain: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WeatherView {
    pub place: Option<String>,
    pub temp: String, pub feels: String, pub summary: String, pub icon: String,
    pub hi: String, pub lo: String, pub wind: String, pub humidity: String,
    pub hours: Vec<HourCell>, pub days: Vec<DayRow>,
    pub updated: String, pub error: Option<String>, pub celsius: bool, pub online: bool,
}

/// WMO weather code -> (words, icon name).
pub fn describe(code: u32) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear", "sun"),
        1 => ("Mostly clear", "sun"),
        2 => ("Partly cloudy", "partly"),
        3 => ("Cloudy", "cloud"),
        45 | 48 => ("Fog", "fog"),
        51 | 53 | 55 | 56 | 57 => ("Drizzle", "rain"),
        61 | 63 | 66 => ("Rain", "rain"),
        65 | 67 => ("Heavy rain", "rain"),
        71 | 73 | 77 => ("Snow", "snow"),
        75 => ("Heavy snow", "snow"),
        80 | 81 => ("Showers", "rain"),
        82 => ("Heavy showers", "rain"),
        85 | 86 => ("Snow showers", "snow"),
        95 | 96 | 99 => ("Thunderstorms", "storm"),
        _ => ("—", "cloud"),
    }
}

const BASE: &str = if cfg!(feature = "net-tls") { "https://" } else { "http://" };

fn get(url: &str) -> Result<Value, String> { crate::net::get_json(url).map_err(|e| e.replace("Couldn't reach", "Couldn't reach the weather service at")) }
use crate::net::enc;

pub fn geocode(name: &str) -> Result<Place, String> {
    // "Austin, TX" -> search "Austin", prefer results matching "TX".
    let (city, hint) = name.split_once(',').map(|(c, h)| (c.trim(), h.trim().to_lowercase())).unwrap_or((name.trim(), String::new()));
    let v = get(&format!("{BASE}geocoding-api.open-meteo.com/v1/search?name={}&count=10&language=en&format=json", enc(city)))?;
    let results = v["results"].as_array().cloned().unwrap_or_default();
    let pick = results.iter().find(|r| !hint.is_empty() && [&r["admin1"], &r["country"], &r["country_code"]].iter().any(|x| x.as_str().is_some_and(|s| s.to_lowercase().starts_with(&hint) || abbrev(s) == hint)))
        .or(results.first()).ok_or_else(|| format!("I couldn't find a place called '{name}'"))?;
    Ok(Place {
        name: pick["name"].as_str().unwrap_or(city).into(),
        region: [pick["admin1"].as_str(), pick["country_code"].as_str()].into_iter().flatten().collect::<Vec<_>>().join(", "),
        lat: pick["latitude"].as_f64().unwrap_or(0.0), lon: pick["longitude"].as_f64().unwrap_or(0.0),
    })
}

/// "Texas" -> "tx" style guesses aren't possible without a table; match the
/// first letters of each word instead ("New York" -> "ny").
fn abbrev(s: &str) -> String { s.split_whitespace().filter_map(|w| w.chars().next()).collect::<String>().to_lowercase() }

pub fn fetch(p: &Place) -> Result<Forecast, String> {
    let v = get(&format!("{BASE}api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
        &current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m,is_day\
        &hourly=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max\
        &timezone=auto&forecast_days=7", p.lat, p.lon))?;
    Ok(parse_forecast(&v))
}

pub fn parse_forecast(v: &Value) -> Forecast {
    let c = &v["current"];
    let f = |x: &Value| x.as_f64().unwrap_or(0.0);
    let now = c["time"].as_str().unwrap_or("").get(..13).unwrap_or("").to_string(); // "2026-11-25T14"
    let h = &v["hourly"];
    let times = h["time"].as_array().cloned().unwrap_or_default();
    let start = times.iter().position(|t| t.as_str().is_some_and(|t| t.get(..13) == Some(now.as_str()))).unwrap_or(0);
    let hours = (start..(start + 12).min(times.len())).map(|i| {
        let hr: u32 = times[i].as_str().and_then(|t| t.get(11..13)).and_then(|x| x.parse().ok()).unwrap_or(0);
        let label = if i == start { "Now".into() } else { format!("{}{}", if hr % 12 == 0 { 12 } else { hr % 12 }, if hr < 12 { "a" } else { "p" }) };
        (label, f(&h["temperature_2m"][i]), h["weather_code"][i].as_u64().unwrap_or(0) as u32)
    }).collect();
    let d = &v["daily"];
    let days = d["time"].as_array().cloned().unwrap_or_default().iter().enumerate().map(|(i, t)| {
        let label = if i == 0 { "Today".into() } else {
            chrono::NaiveDate::parse_from_str(t.as_str().unwrap_or(""), "%Y-%m-%d").map(|x| x.format("%a").to_string()).unwrap_or_default()
        };
        (label, d["weather_code"][i].as_u64().unwrap_or(0) as u32, f(&d["temperature_2m_max"][i]), f(&d["temperature_2m_min"][i]), f(&d["precipitation_probability_max"][i]))
    }).collect();
    Forecast { temp: f(&c["temperature_2m"]), feels: f(&c["apparent_temperature"]), code: c["weather_code"].as_u64().unwrap_or(0) as u32,
        wind: f(&c["wind_speed_10m"]), humidity: f(&c["relative_humidity_2m"]), is_day: c["is_day"].as_u64() != Some(0), hours, days }
}

impl Weather {
    fn deg(&self, c: f64) -> String { format!("{:.0}°", if self.celsius { c } else { c * 9.0 / 5.0 + 32.0 }) }

    fn refresh(&mut self) -> Result<(), String> {
        let p = self.place.clone().ok_or("Set your city first")?;
        match fetch(&p) {
            Ok(f) => { self.cache = Some(f); self.fetched = now_ms(); self.error = None; Ok(()) }
            Err(e) => { self.error = Some(e.clone()); Err(e) }
        }
    }

    fn stale(&self) -> bool { now_ms() - self.fetched > 20 * 60_000 }

    /// A one-line answer for Joy or the home screen.
    pub fn sentence(&self, f: &Forecast, place: &str) -> String {
        let (words, _) = describe(f.code);
        let mut s = format!("{place}: {} and {}", words, self.deg(f.temp));
        if (f.feels - f.temp).abs() >= 2.0 { s += &format!(" (feels like {})", self.deg(f.feels)) }
        if let Some(d) = f.days.first() {
            s += &format!(". High {}, low {}", self.deg(d.2), self.deg(d.3));
            if d.4 >= 30.0 { s += &format!(", {:.0}% chance of rain", d.4) }
        }
        s + "."
    }

    pub fn glance(&self) -> Option<String> {
        let f = self.cache.as_ref()?;
        if now_ms() - self.fetched > 3 * 3600_000 { return None }
        Some(format!("{} {}", self.deg(f.temp), describe(f.code).0))
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "place" | "set_place" => {
                let name = arg_str(a, "name").or_else(|| arg_str(a, "place")).map(str::trim).filter(|n| !n.is_empty()).ok_or("Which city?")?;
                let p = geocode(name).map_err(|e| { self.error = Some(e.clone()); e })?;
                self.place = Some(p.clone());
                self.cache = None;
                let _ = self.refresh();
                (json!(p), true)
            }
            "units" => { self.celsius = a.get("celsius").and_then(Value::as_bool).unwrap_or(!self.celsius); (json!({ "celsius": self.celsius }), true) }
            "refresh" => { self.refresh()?; (json!({}), true) }
            // For a refresh off the main thread: "due" says where to look
            // when the forecast is old, "put" stores what was fetched.
            "due" => (json!(self.place.as_ref().filter(|_| self.stale() || self.cache.is_none())), false),
            "put" => {
                let f: Forecast = serde_json::from_value(a["forecast"].clone()).map_err(|e| e.to_string())?;
                self.cache = Some(f); self.fetched = now_ms(); self.error = None;
                (json!({}), true)
            }
            "now" | "forecast" => {
                // Somewhere else, without changing the saved city.
                if let Some(name) = arg_str(a, "place").or_else(|| arg_str(a, "name")).filter(|n| !n.trim().is_empty()) {
                    let p = geocode(name)?;
                    let f = fetch(&p)?;
                    return Ok((json!({ "text": self.sentence(&f, &p.name), "days": self.days_json(&f) }), false));
                }
                if self.place.is_none() { return Err("I don't know your city yet. Open Weather and enter it, or ask \"weather in Austin\".".into()) }
                let changed = if self.stale() || self.cache.is_none() { self.refresh().is_ok() } else { false };
                let f = self.cache.as_ref().ok_or_else(|| self.error.clone().unwrap_or("No forecast yet".into()))?;
                let name = self.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                (json!({ "text": self.sentence(f, &name), "days": self.days_json(f) }), changed)
            }
            "open" => {
                let changed = self.place.is_some() && (self.stale() || self.cache.is_none()) && self.refresh().is_ok();
                (json!({}), changed)
            }
            "back" => (json!({}), false),
            m => return Err(format!("Weather can't '{m}'")),
        })
    }

    fn days_json(&self, f: &Forecast) -> Value {
        json!(f.days.iter().map(|d| json!({ "day": d.0, "summary": describe(d.1).0, "high": self.deg(d.2), "low": self.deg(d.3), "rain": format!("{:.0}%", d.4) })).collect::<Vec<_>>())
    }

    pub fn view(&self) -> WeatherView {
        let mut v = WeatherView { place: self.place.as_ref().map(|p| p.name.clone()), error: self.error.clone(), celsius: self.celsius, online: cfg!(feature = "net"), ..Default::default() };
        if let Some(f) = &self.cache {
            let (words, icon) = describe(f.code);
            v.temp = self.deg(f.temp);
            v.feels = format!("Feels like {}", self.deg(f.feels));
            v.summary = words.into();
            v.icon = if !f.is_day && icon == "sun" { "moon".into() } else { icon.into() };
            if let Some(d) = f.days.first() { v.hi = self.deg(d.2); v.lo = self.deg(d.3) }
            v.wind = if self.celsius { format!("{:.0} km/h", f.wind) } else { format!("{:.0} mph", f.wind / 1.609) };
            v.humidity = format!("{:.0}%", f.humidity);
            v.hours = f.hours.iter().map(|h| HourCell { label: h.0.clone(), temp: self.deg(h.1), icon: describe(h.2).1.into() }).collect();
            v.days = f.days.iter().map(|d| DayRow { label: d.0.clone(), icon: describe(d.1).1.into(), summary: describe(d.1).0.into(), hi: self.deg(d.2), lo: self.deg(d.3),
                rain: if d.4 >= 20.0 { format!("{:.0}%", d.4) } else { String::new() } }).collect();
            v.updated = format!("Updated {}", crate::say_when(self.fetched));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn reads_open_meteo() {
        let v = json!({
            "current": { "time": "2026-11-25T14:00", "temperature_2m": 21.0, "apparent_temperature": 19.0, "weather_code": 2, "wind_speed_10m": 16.1, "relative_humidity_2m": 40, "is_day": 1 },
            "hourly": { "time": ["2026-11-25T13:00", "2026-11-25T14:00", "2026-11-25T15:00"], "temperature_2m": [20.0, 21.0, 22.0], "weather_code": [1, 2, 61] },
            "daily": { "time": ["2026-11-25", "2026-11-26"], "weather_code": [2, 61], "temperature_2m_max": [23.0, 18.0], "temperature_2m_min": [10.0, 9.0], "precipitation_probability_max": [5, 70] },
        });
        let f = super::parse_forecast(&v);
        assert_eq!(f.hours.len(), 2, "starts at the current hour");
        assert_eq!(f.hours[1].0, "3p");
        let w = super::Weather { place: Some(super::Place { name: "Austin".into(), ..Default::default() }), cache: Some(f.clone()), fetched: crate::store::now_ms(), ..Default::default() };
        assert_eq!(w.sentence(&f, "Austin"), "Austin: Partly cloudy and 70° (feels like 66°). High 73°, low 50°.");
        let view = w.view();
        assert_eq!(view.days[1].label, "Thu");
        assert_eq!(view.days[1].rain, "70%");
        assert_eq!(view.wind, "10 mph");

        // An old forecast drops off the home screen, asks to be fetched
        // again, and comes back once a new one is stored.
        let mut old = super::Weather { fetched: crate::store::now_ms() - 4 * 3600_000, ..w };
        assert_eq!(old.glance(), None);
        assert_eq!(old.handle("due", &serde_json::Value::Null).unwrap().0["name"], "Austin");
        assert!(old.handle("put", &serde_json::json!({ "forecast": f })).unwrap().1);
        assert_eq!(old.glance().as_deref(), Some("70° Partly cloudy"));
        assert!(old.handle("due", &serde_json::Value::Null).unwrap().0.is_null());
    }

    /// Needs the internet: `cargo test -p pine-apps --features net -- --ignored`.
    #[test]
    #[ignore]
    fn live_forecast() {
        let p = super::geocode("Austin, TX").unwrap();
        assert!(p.region.contains("Texas"), "{p:?}");
        let f = super::fetch(&p).unwrap();
        assert_eq!(f.days.len(), 7);
        assert!(!f.hours.is_empty());
    }
}
