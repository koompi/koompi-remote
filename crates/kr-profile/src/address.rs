//! Rules for the device's name and its rendezvous server address.

use std::net::IpAddr;

/// Rendezvous server for a fresh install: KOOMPI's public server on KOOMPI
/// Cloud, reached over secure WebSockets (ARCHITECTURE §2.1).
pub const DEFAULT_SERVER: &str = "wss://koompiremote-nid5.public.koompi.cloud";
pub const MAX_NAME_CHARS: usize = 64;

/// Trimmed, length-capped display name; `None` when blank.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Validate a server address and return its canonical form:
/// "host", "host:port", "ip", "[v6]:port" (raw TCP) → `host:port` (default port 47800);
/// "wss://host[:port][/base]" (or "ws://…" on a LAN) → `wss://host[:port][/base]`
/// (lower-case host, default port 443/80 left out, no trailing slash).
pub fn normalize_server(server: &str) -> Result<String, String> {
    let invalid = || format!("Invalid server address \"{}\": use host, host:port or wss://host[:port]", server.trim());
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
