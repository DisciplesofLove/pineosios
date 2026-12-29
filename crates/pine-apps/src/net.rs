//! The one place pine-apps talks to the internet (weather, store catalogs).

#[cfg(feature = "net")]
pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(8)).build()
        .get(url).call().map_err(|e| format!("Couldn't reach {} ({e})", host(url)))?
        .into_json().map_err(|e| format!("Odd answer from {} ({e})", host(url)))
}

#[cfg(not(feature = "net"))]
pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    Err(format!("This PineOS build has no internet access, so it can't reach {}.", host(url)))
}

/// For services that take a while to answer (the map search): a longer wait, and a name they can see.
#[cfg(feature = "net")]
pub fn get_json_slow(url: &str) -> Result<serde_json::Value, String> {
    ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(20)).user_agent("JoyPhone (PineOS)").build()
        .get(url).call().map_err(|e| format!("Couldn't reach {} ({e})", host(url)))?
        .into_json().map_err(|e| format!("Odd answer from {} ({e})", host(url)))
}

#[cfg(not(feature = "net"))]
pub fn get_json_slow(url: &str) -> Result<serde_json::Value, String> { get_json(url) }

fn host(url: &str) -> String { crate::browser::host(url) }

/// Percent-encode for a URL query.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A file's bytes (up to 50 MB), e.g. a document ATOM made on the PC.
#[cfg(feature = "net")]
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let r = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(30)).build()
        .get(url).call().map_err(|e| format!("Couldn't reach {} ({e})", host(url)))?;
    let mut b = Vec::new();
    r.into_reader().take(50 << 20).read_to_end(&mut b).map_err(|e| format!("The download from {} stopped ({e})", host(url)))?;
    Ok(b)
}

#[cfg(not(feature = "net"))]
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    Err(format!("This PineOS build has no internet access, so it can't reach {}.", host(url)))
}

/// Up to `max` bytes from `url` (more is an error), with its content type and the address it ended at.
#[cfg(feature = "net")]
pub fn get_limited(url: &str, max: usize) -> Result<(Vec<u8>, String, String), String> {
    use std::io::Read;
    let r = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(10)).user_agent("Mozilla/5.0 (Linux; Android 12; PineOS) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36").build()
        .get(url).call().map_err(|e| format!("Couldn't reach {} ({e})", host(url)))?;
    let at = r.get_url().to_string();
    let kind = r.content_type().to_string();
    let mut b = Vec::new();
    r.into_reader().take(max as u64 + 1).read_to_end(&mut b).map_err(|e| format!("{} stopped ({e})", host(url)))?;
    if b.len() > max { return Err(format!("{} sent too much", host(url))) }
    Ok((b, kind, at))
}

#[cfg(not(feature = "net"))]
pub fn get_limited(url: &str, _max: usize) -> Result<(Vec<u8>, String, String), String> {
    Err(format!("This PineOS build has no internet access, so it can't reach {}.", host(url)))
}

/// Undoes %XX in a file name from a link.
pub fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
