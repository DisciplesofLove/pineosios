//! A person's Joy code: what someone scans or taps to add them.
//!
//! It holds the person's signed chat card and nothing else: their address,
//! the name they gave themselves and their public keys. The card proves its
//! own address, so a changed or made-up code is refused, and the chat opens
//! with the right name even while they are offline. It never says where they
//! are on the network; Joy looks that up when it needs to reach them.
//!
//! The same code travels two ways: `joy://add?c=joyadd-…` in a QR code (any
//! camera app opens Joy with it), and a web link for sending in a text. The
//! link keeps the code after the `#`, which a browser never sends to the
//! website.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use joy_chat::Card;

const PREFIX: &str = "joyadd-";
/// The page a texted link opens (disciplesoflove/mfe-agents-quest, public/joy-phone/add.html).
const PAGE: &str = "https://testnet.joymarketplace.io/joy-phone/add.html";

const VERSION: u8 = 1;
const KEY_ADDRESS: u8 = 0;
const WALLET: u8 = 1;

/// `joyadd-…` for this card.
pub fn code(card: &Card) -> Option<String> {
    let bytes = |s: &str, n: usize| hex::decode(s.trim_start_matches("0x")).ok().filter(|b| b.len() == n);
    let (kind, id) = match card.id.strip_prefix("jc") { Some(id) => (KEY_ADDRESS, id), None => (WALLET, card.id.strip_prefix("0x")?) };
    let mut b = vec![VERSION, kind];
    b.extend(bytes(id, 20)?);
    b.extend(bytes(&card.enc, 32)?);
    b.extend(bytes(&card.sign, 32)?);
    b.extend(bytes(&card.signature, 64)?);
    if kind == WALLET { b.extend(bytes(card.wallet_signature.as_deref()?, 65)?) }
    b.extend(card.name.as_bytes());
    Some(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(b)))
}

/// What the QR code says: opens Joy straight away.
pub fn scan_text(code: &str) -> String { format!("joy://add?c={code}") }

/// What goes in a text or email.
pub fn link(code: &str) -> String { format!("{PAGE}#{code}") }

/// True when `text` holds a Joy code, whole or not.
pub fn is_code(text: &str) -> bool { text.contains(PREFIX) }

/// The person whose code is anywhere in `text` (a scan, a link, a pasted message).
pub fn find(text: &str) -> Option<Card> {
    let rest = &text[text.find(PREFIX)? + PREFIX.len()..];
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').unwrap_or(rest.len());
    let raw = URL_SAFE_NO_PAD.decode(&rest[..end]).ok().filter(|r| r.len() < 1000)?;
    let mut at = 0;
    let mut take = |n: usize| { let part = raw.get(at..at + n)?; at += n; Some(part) };
    let head = take(2)?;
    let (version, kind) = (head[0], head[1]);
    if version != VERSION || kind > WALLET { return None }
    let id = hex::encode(take(20)?);
    let (enc, sign, signature) = (hex::encode(take(32)?), hex::encode(take(32)?), hex::encode(take(64)?));
    let wallet_signature = if kind == WALLET { Some(format!("0x{}", hex::encode(take(65)?))) } else { None };
    let name = String::from_utf8(raw[at..].to_vec()).ok()?;
    let card = Card { kind: joy_chat::keys::KIND.into(), id: format!("{}{id}", if kind == WALLET { "0x" } else { "jc" }), name, enc, sign, wallet_signature, signature };
    card.verify().ok()?;
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_carries_a_proven_card() {
        let card = joy_chat::Identity::create("Ann 🌷 Lee").card();
        let c = code(&card).unwrap();
        assert!(c.len() < 300, "short enough to scan: {}", c.len());
        for text in [c.clone(), scan_text(&c), link(&c), format!("Add me on Joy: {}\nSee you!", link(&c)), format!("({c}).")] {
            assert_eq!(find(&text), Some(card.clone()), "{text}");
        }
        assert!(find("no code here").is_none());
    }

    #[test]
    fn a_changed_code_is_refused() {
        let card = joy_chat::Identity::create("Ann").card();
        let c = code(&card).unwrap();
        // Cut off, a different name, and someone else's address.
        assert!(is_code(&c[..60]) && find(&c[..60]).is_none());
        assert!(find(&code(&Card { name: "Mom".into(), ..card.clone() }).unwrap()).is_none());
        assert!(find(&code(&Card { id: joy_chat::Identity::create("Bob").id(), ..card }).unwrap()).is_none());
        assert!(find("joyadd-").is_none());
    }
}
