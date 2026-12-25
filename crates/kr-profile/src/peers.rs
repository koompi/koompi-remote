//! Saved devices and the 9-digit addresses that name them.

use kr_proto::PeerId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub peer_id: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_connected_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentSession {
    pub peer_id: String,
    #[serde(default)]
    pub peer_name: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    pub last_connected_ms: u64,
    /// `data:image/jpeg;base64,...`
    #[serde(default)]
    pub thumbnail: Option<String>,
}

/// Parse a peer address as typed by the user ("123 456 789", "123-456-789").
pub fn parse_peer_id(input: &str) -> Result<PeerId, String> {
    input
        .parse::<PeerId>()
        .map_err(|_| "Invalid address: a KOOMPI Remote ID has 9 digits and doesn't start with 0".to_string())
}

/// Canonical 9-digit form when `input` is a valid ID, else the trimmed input
/// (so stale or hand-edited entries can still be removed).
pub fn canonical_peer_id(input: &str) -> String {
    input.parse::<PeerId>().map(|id| id.to_string()).unwrap_or_else(|_| input.trim().to_string())
}
