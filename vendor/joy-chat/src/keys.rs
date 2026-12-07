//! Who someone is in chat, and how messages to them are sealed.
//!
//! Every person has a signing key (Ed25519) and an encryption key (X25519).
//! Their chat address is either a wallet address they proved they own, or a
//! `jc…` address made from the signing key. A [`Card`] carries the public
//! half and proves the address, so nobody can answer for someone else.

use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, Key, KeyInit, Nonce};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

pub const KIND: &str = "joycreate-chat/1";

fn random32() -> [u8; 32] {
    let mut k = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut k);
    k
}

fn key32(hex_text: &str) -> Result<[u8; 32]> {
    hex::decode(hex_text).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| anyhow!("That isn't a valid key."))
}

fn clean_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string()
}

/// A wallet address as chat writes it: `0x` and 40 lowercase hex digits.
pub fn wallet_address(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase();
    (t.len() == 42 && t.starts_with("0x") && t[2..].chars().all(|c| c.is_ascii_hexdigit())).then_some(t)
}

/// A chat address: a wallet address, or `jc` and 40 hex digits.
pub fn chat_address(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase();
    if t.len() == 42 && t.starts_with("jc") && t[2..].chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(t);
    }
    wallet_address(&t)
}

fn key_address(sign_public: &[u8; 32]) -> String {
    format!("jc{}", hex::encode(&Sha256::digest(sign_public)[..20]))
}

/// What a wallet signs to say "these chat keys are mine".
pub fn wallet_statement(wallet: &str, enc: &str, sign: &str) -> String {
    format!("JoyCreate chat\nI use this wallet as my chat address.\nWallet: {wallet}\nEncryption key: {enc}\nSigning key: {sign}")
}

/// The address that made an Ethereum `personal_sign` signature.
pub fn recover_signer(message: &str, signature_hex: &str) -> Result<String> {
    use sha3::{Digest as _, Keccak256};
    let sig = hex::decode(signature_hex.trim().trim_start_matches("0x")).map_err(|_| anyhow!("The signature isn't hex."))?;
    if sig.len() != 65 {
        bail!("The signature has the wrong length.");
    }
    let mut h = Keccak256::new();
    h.update(format!("\x19Ethereum Signed Message:\n{}", message.len()).as_bytes());
    h.update(message.as_bytes());
    let hash = h.finalize();
    let v = if sig[64] >= 27 { sig[64] - 27 } else { sig[64] };
    let rec = k256::ecdsa::RecoveryId::try_from(v).map_err(|_| anyhow!("The signature is malformed."))?;
    let s = k256::ecdsa::Signature::from_slice(&sig[..64]).map_err(|_| anyhow!("The signature is malformed."))?;
    let key = k256::ecdsa::VerifyingKey::recover_from_prehash(&hash, &s, rec).map_err(|_| anyhow!("The signature doesn't check out."))?;
    let point = key.to_encoded_point(false);
    Ok(format!("0x{}", hex::encode(&Keccak256::digest(&point.as_bytes()[1..])[12..])))
}

/// The public half of an identity. Safe to hand to anyone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub enc: String,
    pub sign: String,
    /// For a wallet address: the wallet's signature over [`wallet_statement`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet_signature: Option<String>,
    /// The signing key's signature over the rest.
    pub signature: String,
}

fn card_text(id: &str, name: &str, enc: &str, sign: &str) -> String {
    format!("{KIND}\n{id}\n{name}\n{enc}\n{sign}")
}

impl Card {
    /// Checks the card proves its own address. Run on every card from outside.
    pub fn verify(&self) -> Result<()> {
        if self.kind != KIND {
            bail!("That isn't a JoyCreate chat card.");
        }
        if self.name.chars().count() > 60 || self.name.chars().any(|c| c.is_control()) {
            bail!("The card's name isn't allowed.");
        }
        let sign = key32(&self.sign)?;
        key32(&self.enc)?;
        let key = VerifyingKey::from_bytes(&sign).map_err(|_| anyhow!("The card's key isn't valid."))?;
        let sig = hex::decode(&self.signature).ok().and_then(|s| Signature::from_slice(&s).ok()).ok_or_else(|| anyhow!("The card isn't signed."))?;
        key.verify(card_text(&self.id, &self.name, &self.enc, &self.sign).as_bytes(), &sig).map_err(|_| anyhow!("The card's signature doesn't check out."))?;
        if self.id.starts_with("jc") {
            if self.id != key_address(&sign) {
                bail!("The card's address doesn't belong to its key.");
            }
        } else {
            let wallet = wallet_address(&self.id).filter(|w| *w == self.id).ok_or_else(|| anyhow!("The card's address isn't valid."))?;
            let proof = self.wallet_signature.as_deref().ok_or_else(|| anyhow!("The card doesn't prove its wallet."))?;
            if recover_signer(&wallet_statement(&wallet, &self.enc, &self.sign), proof)? != wallet {
                bail!("The card's wallet proof was signed by a different wallet.");
            }
        }
        Ok(())
    }

    pub fn has_wallet(&self) -> bool {
        self.id.starts_with("0x")
    }
}

/// This person's keys. Stays on this PC.
#[derive(Serialize, Deserialize, Clone)]
pub struct Identity {
    pub name: String,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub wallet_signature: Option<String>,
    enc_secret: String,
    sign_secret: String,
    /// Seeds this PC's address on the peer-to-peer network.
    pub p2p_seed: String,
}

impl Identity {
    pub fn create(name: &str) -> Identity {
        Identity { name: clean_name(name), wallet: None, wallet_signature: None, enc_secret: hex::encode(random32()), sign_secret: hex::encode(random32()), p2p_seed: hex::encode(random32()) }
    }

    fn signing(&self) -> SigningKey {
        SigningKey::from_bytes(&key32(&self.sign_secret).unwrap_or([0u8; 32]))
    }

    fn enc_secret(&self) -> StaticSecret {
        StaticSecret::from(key32(&self.enc_secret).unwrap_or([0u8; 32]))
    }

    pub fn enc_public(&self) -> String {
        hex::encode(PublicKey::from(&self.enc_secret()).to_bytes())
    }

    pub fn sign_public(&self) -> String {
        hex::encode(self.signing().verifying_key().to_bytes())
    }

    /// This person's chat address.
    pub fn id(&self) -> String {
        match (&self.wallet, &self.wallet_signature) {
            (Some(w), Some(_)) => w.clone(),
            _ => key_address(&self.signing().verifying_key().to_bytes()),
        }
    }

    pub fn set_name(&mut self, name: &str) {
        self.name = clean_name(name);
    }

    /// The text to have the wallet sign before [`Identity::link_wallet`].
    pub fn wallet_statement(&self, wallet: &str) -> Result<String> {
        let w = wallet_address(wallet).ok_or_else(|| anyhow!("That isn't a wallet address."))?;
        Ok(wallet_statement(&w, &self.enc_public(), &self.sign_public()))
    }

    /// Makes the wallet this person's chat address, once its signature checks out.
    pub fn link_wallet(&mut self, wallet: &str, signature: &str) -> Result<()> {
        let w = wallet_address(wallet).ok_or_else(|| anyhow!("That isn't a wallet address."))?;
        if recover_signer(&self.wallet_statement(&w)?, signature)? != w {
            bail!("That signature came from a different wallet.");
        }
        self.wallet = Some(w);
        self.wallet_signature = Some(signature.trim().to_string());
        Ok(())
    }

    pub fn unlink_wallet(&mut self) {
        self.wallet = None;
        self.wallet_signature = None;
    }

    pub fn card(&self) -> Card {
        let (id, enc, sign) = (self.id(), self.enc_public(), self.sign_public());
        let signature = hex::encode(self.signing().sign(card_text(&id, &self.name, &enc, &sign).as_bytes()).to_bytes());
        Card { kind: KIND.into(), wallet_signature: if id.starts_with("0x") { self.wallet_signature.clone() } else { None }, id, name: self.name.clone(), enc, sign, signature }
    }
}

/// A sealed message on its way to one person.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Envelope {
    pub v: u8,
    pub from: Card,
    pub to: String,
    pub nonce: String,
    pub sealed: String,
    pub signature: String,
}

fn shared_key(mine: &StaticSecret, theirs: &str) -> Result<Key> {
    let dh = mine.diffie_hellman(&PublicKey::from(key32(theirs)?));
    let mut out = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(None, dh.as_bytes()).expand(KIND.as_bytes(), &mut out).map_err(|_| anyhow!("key"))?;
    Ok(*Key::from_slice(&out))
}

fn envelope_text(to: &str, nonce: &str, sealed: &[u8]) -> String {
    format!("{KIND}\n{to}\n{nonce}\n{}", hex::encode(Sha256::digest(sealed)))
}

/// Seals `plain` so only `to` can read it, signed so they know who wrote it.
pub fn seal(me: &Identity, to: &Card, plain: &str) -> Result<Envelope> {
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let sealed = ChaCha20Poly1305::new(&shared_key(&me.enc_secret(), &to.enc)?).encrypt(Nonce::from_slice(&nonce), plain.as_bytes()).map_err(|_| anyhow!("Couldn't seal the message."))?;
    let nonce = hex::encode(nonce);
    let signature = hex::encode(me.signing().sign(envelope_text(&to.id, &nonce, &sealed).as_bytes()).to_bytes());
    Ok(Envelope { v: 1, from: me.card(), to: to.id.clone(), nonce, sealed: STANDARD.encode(sealed), signature })
}

/// Opens an envelope addressed to `me`, after checking who sent it.
pub fn open(me: &Identity, env: &Envelope) -> Result<String> {
    if env.v != 1 {
        bail!("That message is from a newer JoyCreate.");
    }
    if env.to != me.id() {
        bail!("That message is for someone else.");
    }
    env.from.verify()?;
    let sealed = STANDARD.decode(&env.sealed).map_err(|_| anyhow!("The message is damaged."))?;
    let key = VerifyingKey::from_bytes(&key32(&env.from.sign)?).map_err(|_| anyhow!("The sender's key isn't valid."))?;
    let sig = hex::decode(&env.signature).ok().and_then(|s| Signature::from_slice(&s).ok()).ok_or_else(|| anyhow!("The message isn't signed."))?;
    key.verify(envelope_text(&env.to, &env.nonce, &sealed).as_bytes(), &sig).map_err(|_| anyhow!("The message's signature doesn't check out."))?;
    let nonce = hex::decode(&env.nonce).ok().filter(|n| n.len() == 12).ok_or_else(|| anyhow!("The message is damaged."))?;
    let plain = ChaCha20Poly1305::new(&shared_key(&me.enc_secret(), &env.from.enc)?).decrypt(Nonce::from_slice(&nonce), sealed.as_ref()).map_err(|_| anyhow!("The message couldn't be opened."))?;
    String::from_utf8(plain).map_err(|_| anyhow!("The message isn't text."))
}

/// The recipient's signed "I have it", so a sender knows the message reached the right PC.
pub fn receipt(me: &Identity, env: &Envelope) -> String {
    hex::encode(me.signing().sign(format!("{KIND}\nreceipt\n{}", env.signature).as_bytes()).to_bytes())
}

pub fn receipt_ok(to: &Card, env: &Envelope, receipt: &str) -> bool {
    let (Ok(key), Some(sig)) = (key32(&to.sign).and_then(|k| VerifyingKey::from_bytes(&k).map_err(|_| anyhow!("key"))), hex::decode(receipt).ok().and_then(|s| Signature::from_slice(&s).ok())) else { return false };
    key.verify(format!("{KIND}\nreceipt\n{}", env.signature).as_bytes(), &sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eth_sign(key: &k256::ecdsa::SigningKey, message: &str) -> (String, String) {
        use sha3::{Digest as _, Keccak256};
        let mut h = Keccak256::new();
        h.update(format!("\x19Ethereum Signed Message:\n{}", message.len()).as_bytes());
        h.update(message.as_bytes());
        let (sig, rec) = key.sign_prehash_recoverable(&h.finalize()).unwrap();
        let mut bytes = sig.to_bytes().to_vec();
        bytes.push(27 + rec.to_byte());
        let point = key.verifying_key().to_encoded_point(false);
        (format!("0x{}", hex::encode(&Keccak256::digest(&point.as_bytes()[1..])[12..])), format!("0x{}", hex::encode(bytes)))
    }

    /// The example from the web3.js documentation, so this matches real wallets.
    #[test]
    fn recovers_a_known_ethereum_signature() {
        let sig = "0xb91467e570a6466aa9e9876cbcd013baba02900b8979d43fe208a4a4f339f5fd6007e74cd82e037b800186422fc2da167c747ef045e5d18a5f5d4300f8e1a0291c";
        assert_eq!(recover_signer("Some data", sig).unwrap(), "0x2c7536e3605d9c16a7a3d7b1898e529396a65c23");
    }

    #[test]
    fn a_key_address_card_proves_itself() {
        let me = Identity::create("  Terry\n");
        assert_eq!(me.name, "Terry");
        let card = me.card();
        assert!(card.id.starts_with("jc") && chat_address(&card.id).is_some());
        card.verify().unwrap();
        assert!(Card { name: "Someone else".into(), ..card.clone() }.verify().is_err());
        assert!(Card { id: Identity::create("x").id(), ..card.clone() }.verify().is_err());
        assert!(Card { id: "0x0000000000000000000000000000000000000001".into(), ..card }.verify().is_err());
    }

    #[test]
    fn a_wallet_becomes_the_address_only_with_its_signature() {
        let wallet_key = k256::ecdsa::SigningKey::random(&mut rand::rngs::OsRng);
        let mut me = Identity::create("Terry");
        let (wallet, _) = eth_sign(&wallet_key, "x");
        let (_, sig) = eth_sign(&wallet_key, &me.wallet_statement(&wallet).unwrap());
        // Someone else's wallet can't be claimed with this signature.
        assert!(me.clone().link_wallet("0x0000000000000000000000000000000000000001", &sig).is_err());
        me.link_wallet(&wallet.to_uppercase().replace("0X", "0x"), &sig).unwrap();
        assert_eq!(me.id(), wallet);
        let card = me.card();
        card.verify().unwrap();
        // The proof covers the keys: it can't be moved onto another person's card.
        let thief = Identity::create("Thief");
        let mut stolen = thief.card();
        stolen.id = wallet.clone();
        stolen.wallet_signature = card.wallet_signature.clone();
        assert!(stolen.verify().is_err());
        me.unlink_wallet();
        assert!(me.id().starts_with("jc"));
    }

    #[test]
    fn only_the_right_person_opens_a_message() {
        let (a, b, c) = (Identity::create("A"), Identity::create("B"), Identity::create("C"));
        let env = seal(&a, &b.card(), "hello").unwrap();
        assert_eq!(open(&b, &env).unwrap(), "hello");
        assert!(open(&c, &env).is_err());
        // Re-addressed to C: the signature no longer matches.
        assert!(open(&c, &Envelope { to: c.id(), ..env.clone() }).is_err());
        // Claiming to be from C: the card is valid but the signature isn't C's.
        assert!(open(&b, &Envelope { from: c.card(), ..env.clone() }).is_err());
        let r = receipt(&b, &env);
        assert!(receipt_ok(&b.card(), &env, &r) && !receipt_ok(&c.card(), &env, &r) && !receipt_ok(&b.card(), &env, "00"));
        let mut bent = env;
        bent.sealed = STANDARD.encode(b"something else entirely!!");
        assert!(open(&b, &bent).is_err());
    }
}
