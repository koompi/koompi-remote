//! Device settings: the on-disk form, validation of what the UI sends, and
//! the mapping onto kr-session's [`HostPolicy`] / [`PeerInfo`].

use std::net::IpAddr;

use kr_session::{HostPolicy, PeerInfo};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::dto::{Language, Permissions, Quality, Settings, ThemePref};
use crate::platform;

/// Rendezvous server for a fresh install: KOOMPI's public server on KOOMPI
/// Cloud, reached over secure WebSockets (ARCHITECTURE §2.1).
pub const DEFAULT_SERVER: &str = "wss://koompiremote-nid5.public.koompi.cloud";
/// Earlier defaults (the local dev server). A saved setting still equal to
/// one of these was never chosen by the user, so it moves to
/// [`DEFAULT_SERVER`]; any other address is kept as typed.
pub const LEGACY_DEFAULT_SERVERS: &[&str] = &["127.0.0.1:47800"];
pub const MAX_NAME_CHARS: usize = 64;
/// Same minimum the UI's password dialog enforces.
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_CHARS: usize = 256;
/// [`StoredSettings::version`] of files this build writes. 1: file transfer
/// was turned on once in the default permissions.
pub const SETTINGS_VERSION: u32 = 1;

/// `settings.json`. Unlike the UI's [`Settings`] it holds the password hash
/// (never sent to the UI). Missing fields take their defaults; an unknown
/// enum value (hand-edited file) falls back to the default for that field
/// only, instead of resetting the whole file (and the password hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredSettings {
    pub display_name: String,
    pub server: String,
    /// argon2id PHC string from `kr_session::hash_password`.
    pub unattended_password_hash: Option<String>,
    pub always_ask: bool,
    pub default_permissions: Permissions,
    #[serde(default, deserialize_with = "or_default")]
    pub quality: Quality,
    #[serde(default, deserialize_with = "or_default")]
    pub theme: ThemePref,
    /// Default `km` (ARCHITECTURE §6.1), also for files written before it existed.
    #[serde(default, deserialize_with = "or_default")]
    pub language: Language,
    pub accept_incoming: bool,
    /// Send anonymous usage counts to KOOMPI (usage.rs, ARCHITECTURE §5.6). On by default,
    /// also for files written before it existed.
    pub usage_counts: bool,
    /// One-time migrations already applied ([`SETTINGS_VERSION`]). 0 in files
    /// written before it existed (the field's own default, not the struct's).
    #[serde(default)]
    pub version: u32,
}

/// Deserialize `T`, or use `T::default()` if the stored value isn't valid.
fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(T::deserialize(value).unwrap_or_else(|e| {
        log::warn!("settings.json: invalid value ({e}); using the default");
        T::default()
    }))
}

impl Default for StoredSettings {
    fn default() -> Self {
        Self {
            display_name: platform::default_display_name(),
            server: DEFAULT_SERVER.into(),
            unattended_password_hash: None,
            always_ask: false,
            default_permissions: Permissions::default(),
            quality: Quality::Balanced,
            theme: ThemePref::System,
            language: Language::Km,
            accept_incoming: true,
            usage_counts: true,
            version: SETTINGS_VERSION,
        }
    }
}

impl StoredSettings {
    /// Repair values a hand-edited or older file may hold, and apply the
    /// one-time migrations (saved by `Stores::open`, so each runs once).
    pub fn normalized(mut self) -> Self {
        if self.version < 1 {
            // File transfer arrived: on by default, like for new installs.
            // Once only, so a user who turns it off afterwards keeps it off.
            log::info!("settings: file transfer turned on in the default permissions");
            self.default_permissions.file_transfer = true;
        }
        self.version = self.version.max(SETTINGS_VERSION);
        self.display_name = clean_name(&self.display_name).unwrap_or_else(platform::default_display_name);
        if normalize_server(&self.server).is_err() {
            log::warn!("invalid server {:?} in settings; using {DEFAULT_SERVER}", self.server);
            self.server = DEFAULT_SERVER.into();
        } else if LEGACY_DEFAULT_SERVERS.contains(&self.server.trim()) {
            log::info!("server {:?} was the old default; using {DEFAULT_SERVER}", self.server);
            self.server = DEFAULT_SERVER.into();
        }
        if self.unattended_password_hash.as_deref().is_some_and(|h| h.trim().is_empty()) {
            self.unattended_password_hash = None;
        }
        self
    }

    pub fn to_ui(&self) -> Settings {
        Settings {
            display_name: self.display_name.clone(),
            server: self.server.clone(),
            unattended_password_set: self.unattended_password_hash.is_some(),
            always_ask: self.always_ask,
            default_permissions: self.default_permissions,
            quality: self.quality,
            theme: self.theme,
            language: self.language,
            accept_incoming: self.accept_incoming,
            usage_counts: self.usage_counts,
        }
    }

    /// The settings after the UI's `update_settings`. `unattendedPasswordSet`
    /// from the UI is ignored: the hash only changes via `set_unattended_password`.
    pub fn with_ui(&self, ui: Settings) -> Result<Self, String> {
        let server = ui.server.trim().to_string();
        normalize_server(&server)?;
        Ok(Self {
            display_name: clean_name(&ui.display_name).unwrap_or_else(|| self.display_name.clone()),
            server,
            unattended_password_hash: self.unattended_password_hash.clone(),
            always_ask: ui.always_ask,
            default_permissions: ui.default_permissions,
            quality: ui.quality,
            theme: ui.theme,
            language: ui.language,
            accept_incoming: ui.accept_incoming,
            usage_counts: ui.usage_counts,
            version: self.version,
        })
    }

    pub fn host_policy(&self) -> HostPolicy {
        HostPolicy {
            accept_incoming: self.accept_incoming,
            password_hash: self.unattended_password_hash.clone(),
            always_ask: self.always_ask,
            default_permissions: self.default_permissions.into(),
            default_quality: self.quality.into(),
        }
    }

    pub fn peer_info(&self, os: &str, app_version: &str) -> PeerInfo {
        PeerInfo { display_name: self.display_name.clone(), os: os.to_string(), app_version: app_version.to_string() }
    }
}

/// Trimmed, length-capped display name; `None` when blank.
fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Validate a server address and return its canonical form:
/// "host", "host:port", "ip", "[v6]:port" (raw TCP) → `host:port` (default port 47800);
/// "wss://host[:port][/base]" (or "ws://…" on a LAN) → `wss://host[:port][/base]`
/// (lower-case host, default port 443/80 left out, no trailing slash).
pub fn normalize_server(server: &str) -> Result<String, String> {
    let invalid = || {
        format!(
            "Invalid server address \"{}\": use host, host:port or wss://host[:port]",
            server.trim()
        )
    };
    let addr = kr_net::ServerAddr::parse(server).map_err(|_| invalid())?;
    let host = addr.host();
    let ip = host.parse::<IpAddr>().ok();
    if ip.is_none() && !is_hostname(host) {
        return Err(invalid());
    }
    if addr.is_websocket() {
        // ServerAddr's Display is already canonical for URLs.
        return Ok(addr.to_string());
    }
    let port = addr.port();
    Ok(match ip {
        Some(IpAddr::V6(v6)) => format!("[{v6}]:{port}"),
        Some(IpAddr::V4(v4)) => format!("{v4}:{port}"),
        None => format!("{}:{port}", host.to_ascii_lowercase()),
    })
}

fn is_hostname(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Rules for a new unattended-access password.
pub fn validate_password(password: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n < MIN_PASSWORD_CHARS {
        return Err(format!("The password must have at least {MIN_PASSWORD_CHARS} characters"));
    }
    if n > MAX_PASSWORD_CHARS {
        return Err(format!("The password must have at most {MAX_PASSWORD_CHARS} characters"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_proto::session as proto;

    fn ui(server: &str) -> Settings {
        Settings {
            display_name: "  Lab PC 7 ".into(),
            server: server.into(),
            unattended_password_set: false,
            always_ask: true,
            default_permissions: Permissions {
                view: true,
                control_input: false,
                clipboard: true,
                file_transfer: false,
            },
            quality: Quality::Speed,
            theme: ThemePref::Light,
            language: Language::En,
            accept_incoming: false,
            usage_counts: false,
        }
    }

    #[test]
    fn defaults() {
        let s = StoredSettings::default();
        assert!(!s.display_name.is_empty());
        assert_eq!(s.server, DEFAULT_SERVER);
        assert!(s.accept_incoming);
        assert!(!s.always_ask);
        assert_eq!(s.quality, Quality::Balanced);
        assert_eq!(s.language, Language::Km);
        assert_eq!(s.to_ui().language, Language::Km);
        assert!(!s.to_ui().unattended_password_set);
        assert!(s.usage_counts && s.to_ui().usage_counts, "usage counts are on by default");
    }

    #[test]
    fn partial_file_fills_defaults() {
        let s: StoredSettings = serde_json::from_str(r#"{"displayName": "Front desk", "alwaysAsk": true}"#).unwrap();
        assert_eq!(s.display_name, "Front desk");
        assert!(s.always_ask);
        assert_eq!(s.server, DEFAULT_SERVER);
        assert!(s.accept_incoming);
        // files written before `language` existed get Khmer
        assert_eq!(s.language, Language::Km);
        // and usage counts on (owner decision: on by default, a switch to turn them off)
        assert!(s.usage_counts);
    }

    #[test]
    fn usage_counts_switch_is_saved() {
        let off = StoredSettings::default().with_ui(ui("example.org")).unwrap();
        assert!(!off.usage_counts);
        let json = serde_json::to_value(&off).unwrap();
        assert_eq!(json["usageCounts"], false);
        let back: StoredSettings = serde_json::from_value(json).unwrap();
        assert!(!back.normalized().usage_counts, "stays off through a restart");
        let mut on = ui("example.org");
        on.usage_counts = true;
        assert!(off.with_ui(on).unwrap().to_ui().usage_counts);
    }

    #[test]
    fn language_is_stored_and_round_trips() {
        let s: StoredSettings = serde_json::from_str(r#"{"language": "en"}"#).unwrap();
        assert_eq!(s.language, Language::En);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["language"], "en");
        let back: StoredSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back.language, Language::En);

        // update_settings path: UI value is applied and returned
        let next = StoredSettings::default().with_ui(ui("example.org")).unwrap();
        assert_eq!(next.language, Language::En);
        assert_eq!(next.to_ui().language, Language::En);
    }

    #[test]
    fn bad_enum_in_file_resets_only_that_field() {
        let s: StoredSettings = serde_json::from_str(
            r#"{"language": "fr", "theme": 7, "quality": "ultra", "unattendedPasswordHash": "phc", "alwaysAsk": true}"#,
        )
        .unwrap();
        assert_eq!(s.language, Language::Km);
        assert_eq!(s.theme, ThemePref::System);
        assert_eq!(s.quality, Quality::Balanced);
        assert_eq!(s.unattended_password_hash.as_deref(), Some("phc"));
        assert!(s.always_ask);
    }

    #[test]
    fn hash_never_reaches_the_ui() {
        let s = StoredSettings { unattended_password_hash: Some("$argon2id$v=19$...".into()), ..Default::default() };
        let ui = serde_json::to_string(&s.to_ui()).unwrap();
        assert!(!ui.contains("argon2"), "{ui}");
        assert!(s.to_ui().unattended_password_set);
    }

    #[test]
    fn update_from_ui_keeps_hash_and_ignores_password_flag() {
        let current = StoredSettings { unattended_password_hash: Some("hash".into()), ..Default::default() };
        let mut incoming = ui("remote.koompi.org");
        incoming.unattended_password_set = false; // UI can't clear the password this way
        let next = current.with_ui(incoming).unwrap();
        assert_eq!(next.unattended_password_hash.as_deref(), Some("hash"));
        assert_eq!(next.display_name, "Lab PC 7");
        assert_eq!(next.server, "remote.koompi.org");
        assert!(next.always_ask);
        assert!(!next.accept_incoming);
        assert_eq!(next.quality, Quality::Speed);
        assert_eq!(next.theme, ThemePref::Light);

        let none = StoredSettings::default();
        let mut incoming = ui("example.org:1234");
        incoming.unattended_password_set = true; // nor set it
        assert_eq!(none.with_ui(incoming).unwrap().unattended_password_hash, None);
    }

    #[test]
    fn blank_name_keeps_previous_and_long_name_is_capped() {
        let current = StoredSettings { display_name: "Old".into(), ..Default::default() };
        let mut incoming = ui("example.org");
        incoming.display_name = "   ".into();
        assert_eq!(current.with_ui(incoming.clone()).unwrap().display_name, "Old");
        incoming.display_name = "x".repeat(500);
        assert_eq!(current.with_ui(incoming).unwrap().display_name.chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn invalid_server_is_rejected() {
        let current = StoredSettings::default();
        for bad in [
            "",
            "   ",
            "foo bar",
            "host:0",
            "host:99999",
            "host:abc",
            "-bad.example",
            "a..b",
            "http://x.org",
            "https://x.org",
            "wss://",
            "wss://a..b",
            "wss://-bad.example",
            "wss://x.org:0",
            "wss://user@x.org",
            "wss://x.org/?q=1",
            "wss://x.org/a b",
        ] {
            assert!(current.with_ui(ui(bad)).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn server_normalization() {
        assert_eq!(normalize_server("example.org").unwrap(), "example.org:47800");
        assert_eq!(normalize_server(" Example.ORG:5000 ").unwrap(), "example.org:5000");
        assert_eq!(normalize_server("10.0.0.2").unwrap(), "10.0.0.2:47800");
        assert_eq!(normalize_server("10.0.0.2:1").unwrap(), "10.0.0.2:1");
        assert_eq!(normalize_server("::1").unwrap(), "[::1]:47800");
        assert_eq!(normalize_server("[::1]:9000").unwrap(), "[::1]:9000");
        assert_eq!(normalize_server("localhost").unwrap(), "localhost:47800");
        // WebSocket (behind an HTTPS proxy).
        assert_eq!(
            normalize_server(" WSS://KoompiRemote-nid5.Public.Koompi.Cloud/ ").unwrap(),
            "wss://koompiremote-nid5.public.koompi.cloud"
        );
        for (input, canonical) in [
            ("wss://remote.example.org:443", "wss://remote.example.org"),
            (
                "wss://r.example.org:8443/kr/",
                "wss://r.example.org:8443/kr",
            ),
            ("ws://10.0.0.2:8080", "ws://10.0.0.2:8080"),
            ("wss://[2001:db8::1]", "wss://[2001:db8::1]"),
        ] {
            assert_eq!(normalize_server(input).unwrap(), canonical, "{input}");
        }
    }

    #[test]
    fn websocket_server_is_accepted_from_the_ui_and_kept() {
        let current = StoredSettings::default();
        let next = current.with_ui(ui("wss://remote.example.org")).unwrap();
        assert_eq!(next.server, "wss://remote.example.org");
        // A stored wss address survives the load-time repair.
        assert_eq!(next.clone().normalized().server, "wss://remote.example.org");
    }

    #[test]
    fn host_policy_mapping() {
        let s = StoredSettings {
            accept_incoming: false,
            unattended_password_hash: Some("phc".into()),
            always_ask: true,
            default_permissions: Permissions {
                view: true,
                control_input: true,
                clipboard: false,
                file_transfer: false,
            },
            quality: Quality::Best,
            ..Default::default()
        };
        assert_eq!(
            s.host_policy(),
            HostPolicy {
                accept_incoming: false,
                password_hash: Some("phc".into()),
                always_ask: true,
                default_permissions: proto::Permissions {
                    view: true,
                    control_input: true,
                    clipboard: false,
                    file_transfer: false
                },
                default_quality: proto::Quality::Best,
            }
        );
        let open = StoredSettings::default().host_policy();
        assert!(open.accept_incoming);
        assert_eq!(open.password_hash, None);
        assert_eq!(open.default_quality, proto::Quality::Balanced);
    }

    #[test]
    fn peer_info_mapping() {
        let s = StoredSettings { display_name: "Studio".into(), ..Default::default() };
        let info = s.peer_info("macOS 15.2", "0.1.0");
        assert_eq!(info.display_name, "Studio");
        assert_eq!(info.os, "macOS 15.2");
        assert_eq!(info.app_version, "0.1.0");
    }

    #[test]
    fn normalized_repairs_bad_values() {
        let s = StoredSettings {
            display_name: "  ".into(),
            server: "not a server".into(),
            unattended_password_hash: Some(" ".into()),
            ..Default::default()
        }
        .normalized();
        assert!(!s.display_name.trim().is_empty());
        assert_eq!(s.server, DEFAULT_SERVER);
        assert_eq!(s.unattended_password_hash, None);
    }

    #[test]
    fn password_rules() {
        assert!(validate_password("").is_err());
        assert!(validate_password("short").is_err());
        assert!(validate_password("12345678").is_ok());
        assert!(validate_password("ពាក្យសម្ងាត់").is_ok());
        assert!(validate_password(&"x".repeat(MAX_PASSWORD_CHARS + 1)).is_err());
    }

    #[test]
    fn file_transfer_is_turned_on_once_for_existing_installs() {
        let old: StoredSettings = serde_json::from_str(
            r#"{"displayName": "Front desk", "defaultPermissions":
                {"view": true, "controlInput": false, "clipboard": true, "fileTransfer": false}}"#,
        )
        .unwrap();
        assert_eq!(old.version, 0);
        let migrated = old.normalized();
        assert_eq!(migrated.version, SETTINGS_VERSION);
        assert_eq!(
            migrated.default_permissions,
            Permissions { view: true, control_input: false, clipboard: true, file_transfer: true },
            "only file transfer changes"
        );
        assert_eq!(migrated.display_name, "Front desk");

        // The user turns it off: it stays off, through saves and restarts.
        let mut incoming = ui("example.org");
        incoming.default_permissions.file_transfer = false;
        let off = migrated.with_ui(incoming).unwrap();
        assert_eq!(off.version, SETTINGS_VERSION);
        let saved = serde_json::to_string(&off).unwrap();
        assert!(saved.contains(r#""version":1"#), "{saved}");
        let reloaded: StoredSettings = serde_json::from_str(&saved).unwrap();
        assert!(!reloaded.normalized().default_permissions.file_transfer);

        // New installs have it on and need no migration.
        let fresh = StoredSettings::default();
        assert!(fresh.default_permissions.file_transfer);
        assert_eq!(fresh.version, SETTINGS_VERSION);
        // A file from a newer build keeps its version.
        let newer = StoredSettings { version: SETTINGS_VERSION + 1, ..fresh };
        assert_eq!(newer.normalized().version, SETTINGS_VERSION + 1);
    }

    #[test]
    fn stores_open_saves_the_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let old = r#"{"defaultPermissions":
            {"view": true, "controlInput": true, "clipboard": true, "fileTransfer": false}}"#;
        std::fs::write(&path, old).unwrap();
        let stores = crate::state::Stores::open(dir.path());
        assert!(stores.settings.get().default_permissions.file_transfer);
        let on_disk: StoredSettings = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk.version, SETTINGS_VERSION);
        assert!(on_disk.default_permissions.file_transfer);

        // Off by the user, then the app restarts: still off.
        stores
            .settings
            .update(|s| {
                s.default_permissions.file_transfer = false;
                Ok(())
            })
            .unwrap();
        let reopened = crate::state::Stores::open(dir.path());
        assert!(!reopened.settings.get().default_permissions.file_transfer);
    }

    #[test]
    fn old_default_server_moves_to_the_public_server() {
        let old = StoredSettings { server: "127.0.0.1:47800".into(), ..StoredSettings::default() };
        assert_eq!(old.normalized().server, DEFAULT_SERVER);
        let own = StoredSettings { server: "192.168.1.29:47800".into(), ..StoredSettings::default() };
        assert_eq!(own.normalized().server, "192.168.1.29:47800");
        assert!(normalize_server(DEFAULT_SERVER).is_ok());
    }
}
