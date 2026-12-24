//! Brand logos of the Joy Store's own catalog, kept in the app so they show
//! right away, offline and on every kind of phone. Asking the web sites isn't
//! enough here: several (Google's, for one) send a signed-out phone to a
//! sign-in page, whose icon is a different one.
//!
//! The marks belong to their owners and are shown only to name their apps.
//! Drawings: Simple Icons and SVG Logos (gilbarbara/logos), both CC0.
//! A phone that has the app still shows the app's own icon over these.

macro_rules! logos { ($($id:literal),* $(,)?) => { &[$(($id, include_str!(concat!("../logos/", $id, ".svg")))),*] } }

const LOGOS: &[(&str, &str)] = logos![
    "telegram", "whatsapp", "tiktok", "instagram", "facebook", "messenger", "snapchat", "x", "maps", "wikipedia", "youtube",
    "google", "gmail", "google-maps", "google-drive", "google-docs", "google-photos", "google-calendar", "google-meet",
    "netflix", "amazon", "uber", "reddit", "discord", "element", "mail", "music", "translate", "github",
];

fn data_url(svg: &str) -> String { format!("data:image/svg+xml;base64,{}", crate::b64::encode(svg.as_bytes())) }

/// The logo of the catalog app at this web address, as a data: URL.
pub fn for_site(url: &str) -> Option<String> {
    let host = crate::siteicon::host_of(url);
    if host.is_empty() { return None }
    let id = &crate::market::catalog().iter().find(|a| crate::siteicon::host_of(&a.url) == host)?.id;
    LOGOS.iter().find(|l| l.0 == id).map(|l| data_url(l.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_app_has_its_own_logo() {
        let mut seen = std::collections::HashSet::new();
        for a in crate::market::catalog() {
            let l = for_site(&a.url).unwrap_or_else(|| panic!("{} has no logo", a.name));
            assert!(seen.insert(l), "{} shows another app's logo", a.name);
        }
        assert_eq!(LOGOS.len(), seen.len());
        assert!(for_site("https://shop.example.com").is_none());
    }
}
