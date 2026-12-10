//! Peer addresses ("KOOMPI IDs").
//!
//! Every device owns a long-term ed25519 identity key. Its public address is a
//! 9-digit number derived deterministically from that key, so the address is
//! stable across restarts and the rendezvous server can verify ownership with a
//! signature challenge (a peer cannot squat someone else's ID without the key).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// A 9-digit peer address in the range 100_000_000..=999_999_999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PeerId(u32);

pub const PEER_ID_MIN: u32 = 100_000_000;
pub const PEER_ID_MAX: u32 = 999_999_999;

impl PeerId {
    /// Construct from a raw number; `None` if it isn't a valid 9-digit ID.
    pub fn new(raw: u32) -> Option<Self> {
        (PEER_ID_MIN..=PEER_ID_MAX).contains(&raw).then_some(Self(raw))
    }

    pub fn get(self) -> u32 {
        self.0
    }

    /// Derive the address from the first 8 bytes of a digest of the identity
    /// public key. Callers pass the digest (kr-net uses BLAKE3 of the ed25519
    /// public key) so this crate stays free of crypto dependencies.
    pub fn from_key_digest(digest: &[u8; 32]) -> Self {
        let mut b = [0u8; 8];
        b.copy_from_slice(&digest[..8]);
        let span = u64::from(PEER_ID_MAX - PEER_ID_MIN + 1);
        let raw = PEER_ID_MIN + (u64::from_le_bytes(b) % span) as u32;
        Self(raw)
    }

    /// Human format used everywhere in the UI: `123 456 789`.
    pub fn display_grouped(self) -> String {
        let s = self.0.to_string();
        format!("{} {} {}", &s[0..3], &s[3..6], &s[6..9])
    }
}

impl fmt::Display for PeerId {
    /// Canonical form is the plain 9 digits (no spaces).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid peer id (expected 9 digits)")]
pub struct InvalidPeerId;

impl FromStr for PeerId {
    type Err = InvalidPeerId;

    /// Accepts `123456789`, `123 456 789`, `123-456-789`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let digits: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
        if digits.len() != 9 || !digits.chars().all(|c| c.is_ascii_digit()) {
            return Err(InvalidPeerId);
        }
        digits.parse::<u32>().ok().and_then(PeerId::new).ok_or(InvalidPeerId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format() {
        let id: PeerId = "123 456-789".parse().unwrap();
        assert_eq!(id.get(), 123_456_789);
        assert_eq!(id.to_string(), "123456789");
        assert_eq!(id.display_grouped(), "123 456 789");
        assert!("012345678".parse::<PeerId>().is_err());
        assert!("12345678".parse::<PeerId>().is_err());
    }

    #[test]
    fn derived_ids_are_in_range() {
        for seed in 0u8..=255 {
            let id = PeerId::from_key_digest(&[seed; 32]);
            assert!((PEER_ID_MIN..=PEER_ID_MAX).contains(&id.get()));
        }
    }
}
