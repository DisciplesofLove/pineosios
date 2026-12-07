//! Topics, as the Electron app names them (`src/lib/hyper/discovery.ts`): a
//! topic is a (scope, subject) pair, and its 32-byte discovery key is the
//! first half of blake2b-512 over `joycreate:<scope>:<subject>`. Every PC
//! computes the same key for the same topic without asking anyone.

use blake2::{Blake2b512, Digest};

/// Joy AI's learning record: rounds, checks and add-on hashes per area,
/// from every paired PC. Numbers and hashes only, never chats.
pub const JOY_AI_LEARNING: (&str, &str) = ("joy-ai-learning", "record");
/// A.T.O.M's memory (preferences, facts, lessons), kept the same on the
/// owner's paired PCs.
pub const ATOM_MEMORY: (&str, &str) = ("atom-memory", "owner");
/// What A.T.O.M did: one entry per finished run (request, steps, result).
pub const ATOM_ACTIVITY: (&str, &str) = ("atom-activity", "runs");

/// The discovery key for a topic, as hex (same as Electron's `topicKey`).
pub fn topic_key(scope: &str, subject: &str) -> [u8; 32] {
    let mut h = Blake2b512::new();
    h.update(format!("joycreate:{scope}:{subject}").as_bytes());
    let full = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&full[..32]);
    out
}

pub fn topic_key_hex(scope: &str, subject: &str) -> String {
    hex::encode(topic_key(scope, subject))
}

/// The name this PC's writable core for a topic is derived from (same
/// string as Electron's corestore name).
pub fn core_name(scope: &str, subject: &str) -> String {
    format!("joycreate/{scope}/{subject}")
}

/// Scopes and subjects: short, printable, no slashes in the scope.
pub fn check(scope: &str, subject: &str) -> anyhow::Result<()> {
    let ok = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@".contains(c));
    if !ok(scope, 64) {
        anyhow::bail!("A topic's scope is 1-64 letters, numbers, dashes or dots.");
    }
    if !ok(subject, 128) {
        anyhow::bail!("A topic's subject is 1-128 letters, numbers, dashes, dots or colons.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_matches_electron() {
        let mut h = Blake2b512::new();
        h.update(b"joycreate:provenance:agent-1");
        assert_eq!(topic_key_hex("provenance", "agent-1"), hex::encode(&h.finalize()[..32]));
        // Computed by Node exactly as the Electron app does.
        assert_eq!(topic_key_hex("atom-memory", "owner"), "7028ba54d01a9b802c59eb53e62264e6ae5dc5be1959e4b67521cf78c2924b04");
        assert_eq!(core_name("provenance", "agent-1"), "joycreate/provenance/agent-1");
        assert!(check("atom-memory", "owner").is_ok());
        assert!(check("a/b", "x").is_err());
    }
}
