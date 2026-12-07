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
