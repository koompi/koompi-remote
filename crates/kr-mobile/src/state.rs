//! The snapshot the app's screens are drawn from.
//!
//! One JSON document, published whole after every change. Its shape is
//! `RemoteState` in `apps/mobile/modules/remote/module.contract`; change both
//! together. Text for people never appears here, only reason codes that the app
//! translates (ARCHITECTURE §6.1).

use kr_profile::peers::{Contact, RecentSession};
use kr_proto::PeerId;
use kr_session::{SessionSnapshot, SessionState, TransferDirection, TransferInfo, TransferState};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteState {
    /// Grows with every change.
    pub revision: u64,
    /// `offline`, `connecting` or `online`.
    pub network: &'static str,
    /// Canonical address of the rendezvous server.
    pub server: String,
    pub default_server: bool,
    /// Name sent to the computers this device connects to.
    pub device_name: String,
    /// `km` or `en`.
    pub language: String,
    pub clipboard_sync: bool,
    /// Fingers move the pointer like on a laptop's trackpad instead of touching the screen directly.
    pub trackpad: bool,
    /// `speed`, `balanced` or `best`.
    pub quality: String,
    /// Key of this device, compared by eye with the other side.
    pub fingerprint: String,
    pub version: String,
    pub devices: Vec<Device>,
    pub session: Option<Session>,
}

/// A computer on Home: an address book entry, a recent session, or both.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub peer_id: String,
    /// `123 456 789`
    pub address: String,
    /// Address book name, else the name the computer gave; may be empty.
    pub name: String,
    pub os: String,
    pub saved: bool,
    pub favorite: bool,
    /// 0 when never connected.
    pub last_connected_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub peer_id: String,
    pub address: String,
    pub name: String,
    pub os: String,
    /// `connecting`, `authenticating`, `awaiting_accept`, `connected`, `closed` or `failed`.
    pub state: &'static str,
    /// `ReasonCode::as_str`, or empty.
    pub reason: String,
    /// Password attempts left, or -1.
    pub attempts_left: i64,
    /// Verified key of the other device; empty until the secure channel is up.
    pub fingerprint: String,
    pub can_control: bool,
    pub can_clipboard: bool,
    pub can_files: bool,
    pub displays: Vec<Display>,
    pub active_display: u32,
    pub fps: u32,
    pub kbps: u32,
    /// -1 until measured.
    pub latency_ms: i64,
    pub messages: Vec<Message>,
    pub unread: u32,
    pub transfers: Vec<Transfer>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: u32,
    pub from_me: bool,
    pub text: String,
    pub sent_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: u32,
    pub name: String,
    pub sending: bool,
    pub size: u64,
    pub done: u64,
    /// `waiting`, `active`, `done`, `failed` or `cancelled`.
    pub state: &'static str,
    /// `TransferReason::as_str`, or empty.
    pub reason: String,
}

/// `settings.json` of the mobile app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Empty: the name the system gives this device.
    pub device_name: String,
    pub server: String,
    pub language: String,
    pub clipboard_sync: bool,
    pub trackpad: bool,
    pub quality: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_name: String::new(),
            server: kr_profile::address::DEFAULT_SERVER.into(),
            language: "km".into(),
            clipboard_sync: true,
            trackpad: false,
            quality: "balanced".into(),
        }
    }
}

/// `123456789` as `123 456 789`; anything else unchanged.
pub fn grouped(peer_id: &str) -> String {
    match peer_id.len() {
        9 if peer_id.is_ascii() => {
            format!("{} {} {}", &peer_id[..3], &peer_id[3..6], &peer_id[6..])
        }
        _ => peer_id.to_string(),
    }
}

/// Address book and recent sessions as one list: favourites first, then the
/// most recently used, then by name.
pub fn devices(contacts: &[Contact], recent: &[RecentSession]) -> Vec<Device> {
    let mut list: Vec<Device> = contacts
        .iter()
        .map(|c| {
            let seen = recent.iter().find(|r| r.peer_id == c.peer_id);
            let given = || seen.and_then(|r| r.peer_name.clone()).unwrap_or_default();
            Device {
                peer_id: c.peer_id.clone(),
                address: grouped(&c.peer_id),
                name: if c.alias.is_empty() { given() } else { c.alias.clone() },
                os: seen.and_then(|r| r.os.clone()).unwrap_or_default(),
                saved: true,
                favorite: c.favorite,
                last_connected_ms: c.last_connected_ms.or(seen.map(|r| r.last_connected_ms)).unwrap_or(0),
            }
        })
        .collect();
    list.extend(recent.iter().filter(|r| contacts.iter().all(|c| c.peer_id != r.peer_id)).map(|r| Device {
        peer_id: r.peer_id.clone(),
        address: grouped(&r.peer_id),
        name: r.peer_name.clone().unwrap_or_default(),
        os: r.os.clone().unwrap_or_default(),
        saved: false,
        favorite: false,
        last_connected_ms: r.last_connected_ms,
    }));
    list.sort_by(|a, b| {
        (b.favorite, b.last_connected_ms)
            .cmp(&(a.favorite, a.last_connected_ms))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

pub fn state_name(state: SessionState) -> &'static str {
    match state {
        SessionState::Connecting => "connecting",
        SessionState::Authenticating => "authenticating",
        SessionState::AwaitingAccept => "awaiting_accept",
        SessionState::Connected => "connected",
        SessionState::Closed => "closed",
        SessionState::Failed => "failed",
    }
}

impl Session {
    pub fn new(peer: PeerId, id: String) -> Self {
        let peer_id = peer.to_string();
        Self {
            id,
            address: grouped(&peer_id),
            peer_id,
            name: String::new(),
            os: String::new(),
            state: "connecting",
            reason: String::new(),
            attempts_left: -1,
            fingerprint: String::new(),
            can_control: false,
            can_clipboard: false,
            can_files: false,
            displays: Vec::new(),
            active_display: 0,
            fps: 0,
            kbps: 0,
            latency_ms: -1,
            messages: Vec::new(),
            unread: 0,
            transfers: Vec::new(),
        }
    }

    pub fn apply(&mut self, snap: &SessionSnapshot) {
        let granted = snap.granted.unwrap_or_default();
        self.state = state_name(snap.state);
        self.reason = snap.reason_code.map(|c| c.as_str().to_string()).unwrap_or_default();
        self.attempts_left = snap.attempts_left.map_or(-1, i64::from);
        self.fingerprint = snap.peer_fingerprint.clone().unwrap_or_default();
        if let Some(name) = &snap.peer_name {
            self.name = name.clone();
        }
        if let Some(os) = &snap.peer_os {
            self.os = os.clone();
        }
        self.can_control = granted.control_input;
        self.can_clipboard = granted.clipboard;
        self.can_files = granted.file_transfer;
    }
}

impl From<&TransferInfo> for Transfer {
    fn from(t: &TransferInfo) -> Self {
        Self {
            id: t.transfer_id,
            name: t.name.clone(),
            sending: t.direction == TransferDirection::Send,
            size: t.size,
            done: t.transferred,
            state: match t.state {
                TransferState::Waiting => "waiting",
                TransferState::Active => "active",
                TransferState::Done => "done",
                TransferState::Failed => "failed",
                TransferState::Cancelled => "cancelled",
            },
            reason: t.reason.map(|r| r.as_str().to_string()).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_merge_contacts_and_recents() {
        let contact = |id: &str, alias: &str, favorite| Contact {
            peer_id: id.into(),
            alias: alias.into(),
            tags: vec![],
            favorite,
            last_connected_ms: None,
        };
        let recent = |id: &str, name: &str, at| RecentSession {
            peer_id: id.into(),
            peer_name: Some(name.into()),
            os: Some("Windows 11".into()),
            last_connected_ms: at,
            thumbnail: None,
        };
        let list = devices(
            &[contact("111111111", "", false), contact("222222222", "Shop", true), contact("333333333", "Aunt", false)],
            &[recent("444444444", "LAB-4", 50), recent("111111111", "OFFICE", 90)],
        );
        let rows: Vec<_> = list.iter().map(|d| (d.name.as_str(), d.address.as_str(), d.saved)).collect();
        assert_eq!(
            rows,
            [
                ("Shop", "222 222 222", true),
                ("OFFICE", "111 111 111", true),
                ("LAB-4", "444 444 444", false),
                ("Aunt", "333 333 333", true),
            ]
        );
        assert_eq!((list[1].os.as_str(), list[1].last_connected_ms), ("Windows 11", 90));
    }

    #[test]
    fn grouping() {
        assert_eq!(grouped("482113907"), "482 113 907");
        assert_eq!(grouped("12"), "12");
    }
}
