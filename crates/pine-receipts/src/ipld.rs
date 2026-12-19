//! The part of JoyCreate's IPLD code (`joy-ai-public::ipld`) receipts need:
//! dag-cbor encoding of JSON, byte for byte what `@ipld/dag-cbor` writes in
//! the Electron app (map keys sorted length-first then bytewise, integers
//! as integers, other numbers as 64-bit floats), and CIDv1 sha2-256 names
//! in base32 ("bafy…").

use anyhow::{bail, Context, Result};
use serde_json::{Number, Value};
use sha2::{Digest, Sha256};

pub const DAG_CBOR: u64 = 0x71;
const SHA2_256: u64 = 0x12;

fn varint(mut n: u64, out: &mut Vec<u8>) {
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn read_varint(b: &[u8], i: &mut usize) -> Result<u64> {
    let (mut n, mut shift) = (0u64, 0);
    loop {
        let byte = *b.get(*i).context("short varint")?;
        *i += 1;
        n |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Ok(n);
        }
        shift += 7;
        if shift > 63 {
            bail!("varint too long");
        }
    }
}

/// A CIDv1 with a sha2-256 digest.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cid {
    pub codec: u64,
    pub digest: [u8; 32],
}

const B32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

impl Cid {
    pub fn of(codec: u64, bytes: &[u8]) -> Cid {
        Cid { codec, digest: Sha256::digest(bytes).into() }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        varint(1, &mut out);
        varint(self.codec, &mut out);
        varint(SHA2_256, &mut out);
        varint(32, &mut out);
        out.extend_from_slice(&self.digest);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Cid> {
        let mut i = 0;
        if read_varint(b, &mut i)? != 1 {
            bail!("only CIDv1");
        }
        let codec = read_varint(b, &mut i)?;
        if read_varint(b, &mut i)? != SHA2_256 || read_varint(b, &mut i)? != 32 || b.len() != i + 32 {
            bail!("only sha2-256 CIDs");
        }
        Ok(Cid { codec, digest: b[i..].try_into().unwrap() })
    }

    /// Lowercase base32 multibase ("b…"), the form `CID.toString()` gives.
    pub fn to_string_b32(&self) -> String {
        let bytes = self.to_bytes();
        let mut s = String::from("b");
        let (mut buf, mut bits) = (0u32, 0);
        for &b in &bytes {
            buf = (buf << 8) | b as u32;
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                s.push(B32[((buf >> bits) & 31) as usize] as char);
            }
        }
        if bits > 0 {
            s.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
        }
        s
    }

    pub fn parse(s: &str) -> Result<Cid> {
        let body = s.strip_prefix('b').context("only base32 CIDs")?;
        let (mut buf, mut bits, mut out) = (0u32, 0, Vec::new());
        for c in body.bytes() {
            let v = B32.iter().position(|&x| x == c).context("bad base32")? as u32;
            buf = (buf << 5) | v;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
        Cid::from_bytes(&out)
    }
}

impl std::fmt::Display for Cid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_string_b32())
    }
}

fn head(major: u8, n: u64, out: &mut Vec<u8>) {
    let m = major << 5;
    if n < 24 {
        out.push(m | n as u8);
    } else if n <= 0xff {
        out.extend_from_slice(&[m | 24, n as u8]);
    } else if n <= 0xffff {
        out.push(m | 25);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else if n <= 0xffff_ffff {
        out.push(m | 26);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(m | 27);
        out.extend_from_slice(&n.to_be_bytes());
    }
}

fn number(n: &Number, out: &mut Vec<u8>) {
    // JS numbers: integral ones are CBOR integers, the rest 64-bit floats.
    let int = n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0).map(|f| f as i64));
    match (int, n.as_u64()) {
        (_, Some(u)) => head(0, u, out),
        (Some(i), _) if i >= 0 => head(0, i as u64, out),
        (Some(i), _) => head(1, (-1 - i) as u64, out),
        (None, _) => {
            out.push(0xfb);
            out.extend_from_slice(&n.as_f64().unwrap_or(0.0).to_be_bytes());
        }
    }
}

fn sorted_keys<'a, T>(entries: impl Iterator<Item = (&'a String, T)>) -> Vec<(&'a String, T)> {
    let mut v: Vec<(&String, T)> = entries.collect();
    v.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.as_bytes().cmp(b.0.as_bytes())));
    v
}

fn encode_json(v: &Value, out: &mut Vec<u8>) -> Result<()> {
    match v {
        Value::Null => out.push(0xf6),
        Value::Bool(b) => out.push(if *b { 0xf5 } else { 0xf4 }),
        Value::Number(n) => number(n, out),
        Value::String(s) => {
            head(3, s.len() as u64, out);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Array(a) => {
            head(4, a.len() as u64, out);
            for x in a {
                encode_json(x, out)?;
            }
        }
        Value::Object(m) => {
            head(5, m.len() as u64, out);
            for (k, x) in sorted_keys(m.iter()) {
                head(3, k.len() as u64, out);
                out.extend_from_slice(k.as_bytes());
                encode_json(x, out)?;
            }
        }
    }
    Ok(())
}

pub fn encode_value(v: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    encode_json(v, &mut out)?;
    Ok(out)
}
