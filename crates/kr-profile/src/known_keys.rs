//! Identity-key pinning (`known_keys.json`, trust on first use).
//!
//! The first time a viewer session to a device reaches `Connected`, that
//! device's verified ed25519 key is pinned. Every later connect passes the pin
//! to kr-session as `ConnectOptions::expected_key`; a device that presents a
//! different key fails with `identity_changed` before anything is sent to it.
//! Only `forget_peer_key` replaces a pin. Host-side sessions never pin.
//!
//! Pure functions over the map so they can be tested without the app.

use std::collections::BTreeMap;

use kr_proto::PeerId;
use serde::{Deserialize, Serialize};

/// Peer ID (9 digits) → pinned key.
pub type KnownKeys = BTreeMap<String, KnownKey>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownKey {
    /// ed25519 public key, 64 lowercase hex chars.
    pub key: String,
    pub first_seen_ms: u64,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinOutcome {
    /// First connection: the key is now pinned.
    Pinned,
    /// Same key as pinned; `lastSeenMs` updated.
    Matched,
    /// A different key connected (only possible if the connect bypassed the
    /// pin). The pin is kept; nothing is written.
    Mismatch,
}

/// The pinned key for `peer`, if any. An unreadable entry counts as no pin
/// (logged), so the next connection pins again.
pub fn expected_key(keys: &KnownKeys, peer: PeerId) -> Option<[u8; 32]> {
    let entry = keys.get(&peer.to_string())?;
    let key = from_hex(&entry.key);
    if key.is_none() {
        tracing::warn!("known_keys.json: unreadable key for {peer}; it will be pinned again");
    }
    key
}

/// Record that `peer` connected with `key` (a viewer session reached `Connected`).
pub fn record(keys: &mut KnownKeys, peer: PeerId, key: &[u8; 32], now_ms: u64) -> PinOutcome {
    let hex = to_hex(key);
    match keys.get_mut(&peer.to_string()) {
        Some(entry) if from_hex(&entry.key).is_some() => {
            if entry.key == hex {
                entry.last_seen_ms = now_ms;
                PinOutcome::Matched
            } else {
                PinOutcome::Mismatch
            }
        }
        _ => {
            keys.insert(peer.to_string(), KnownKey { key: hex, first_seen_ms: now_ms, last_seen_ms: now_ms });
            PinOutcome::Pinned
        }
    }
}

/// Forget the pin of `peer`. Returns whether there was one.
pub fn forget(keys: &mut KnownKeys, peer: PeerId) -> bool {
    keys.remove(&peer.to_string()).is_some()
}

pub fn to_hex(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::JsonStore;

    fn peer() -> PeerId {
        PeerId::new(482_113_907).unwrap()
    }

    #[test]
    fn hex_round_trip() {
        let key: [u8; 32] = std::array::from_fn(|i| (i * 7 + 1) as u8);
        let hex = to_hex(&key);
        assert_eq!(hex.len(), 64);
        assert_eq!(from_hex(&hex), Some(key));
        assert_eq!(from_hex(&hex.to_uppercase()), Some(key));
        assert_eq!(from_hex("abcd"), None);
        assert_eq!(from_hex(&"zz".repeat(32)), None);
        assert_eq!(from_hex(&"é".repeat(32)), None);
    }

    #[test]
    fn first_connection_pins_then_matches() {
        let mut keys = KnownKeys::new();
        let key = [7u8; 32];
        assert_eq!(expected_key(&keys, peer()), None);
        assert_eq!(record(&mut keys, peer(), &key, 10), PinOutcome::Pinned);
        assert_eq!(expected_key(&keys, peer()), Some(key));
        assert_eq!(record(&mut keys, peer(), &key, 20), PinOutcome::Matched);
        let entry = &keys["482113907"];
        assert_eq!((entry.first_seen_ms, entry.last_seen_ms), (10, 20));
    }

    #[test]
    fn different_key_keeps_the_pin() {
        let mut keys = KnownKeys::new();
        record(&mut keys, peer(), &[1; 32], 1);
        assert_eq!(record(&mut keys, peer(), &[2; 32], 2), PinOutcome::Mismatch);
        assert_eq!(expected_key(&keys, peer()), Some([1; 32]));
        assert_eq!(keys["482113907"].last_seen_ms, 1);
    }

    #[test]
    fn forget_clears_the_pin() {
        let mut keys = KnownKeys::new();
        record(&mut keys, peer(), &[1; 32], 1);
        assert!(forget(&mut keys, peer()));
        assert!(!forget(&mut keys, peer()));
        assert_eq!(expected_key(&keys, peer()), None);
        assert_eq!(record(&mut keys, peer(), &[2; 32], 2), PinOutcome::Pinned);
    }

    #[test]
    fn unreadable_entry_is_repinned() {
        let mut keys = KnownKeys::new();
        keys.insert("482113907".into(), KnownKey { key: "garbage".into(), first_seen_ms: 1, last_seen_ms: 1 });
        assert_eq!(expected_key(&keys, peer()), None);
        assert_eq!(record(&mut keys, peer(), &[3; 32], 5), PinOutcome::Pinned);
        assert_eq!(expected_key(&keys, peer()), Some([3; 32]));
    }

    #[test]
    fn store_round_trip_and_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_keys.json");
        let store: JsonStore<KnownKeys> = JsonStore::open(path.clone(), KnownKeys::new);
        store
            .update(|k| {
                record(k, peer(), &[9; 32], 42);
                Ok(())
            })
            .unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["482113907"]["key"], to_hex(&[9; 32]));
        assert_eq!(json["482113907"]["firstSeenMs"], 42);
        assert_eq!(json["482113907"]["lastSeenMs"], 42);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let reopened: JsonStore<KnownKeys> = JsonStore::open(path.clone(), KnownKeys::new);
        assert_eq!(reopened.read(|k| expected_key(k, peer())), Some([9; 32]));

        std::fs::write(&path, b"[not, a map").unwrap();
        let reset: JsonStore<KnownKeys> = JsonStore::open(path.clone(), KnownKeys::new);
        assert!(reset.get().is_empty());
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("known_keys.json.corrupt-"))
            .count();
        assert_eq!(backups, 1);
    }
}
