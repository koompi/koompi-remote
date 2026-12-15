//! Admin API for KOOMPI's admin dashboard, served on the HTTP/WebSocket
//! listener ([`crate::ws`]).
//!
//! Off unless an admin token is configured ([`ServerConfig::admin_token`],
//! `--admin-token` / `KR_ADMIN_TOKEN`). Without one, `/v1/admin/*` answers
//! `404` exactly like any unknown path. With one:
//!
//! * `GET /v1/admin/stats` — server numbers. Counts only: never IDs, keys or
//!   IP addresses. Totals reset on restart (`started_at` tells).
//! * `GET /v1/admin/ids/{id}` — one ID's binding: whether it is bound, online,
//!   when the owner was last seen, and a short key fingerprint (first 8 hex
//!   digits of BLAKE3(public key), the same digits that start the key
//!   fingerprint the app shows). Never the key itself.
//! * `DELETE /v1/admin/ids/{id}` — release the binding of an offline ID so
//!   the next key to register it owns it (`204`; `404 not_bound`;
//!   `409 online` while a device holds it). Durable: a tombstone in the
//!   binding log, fsync'ed.
//!
//! Every request needs `Authorization: Bearer <token>`, compared in constant
//! time; otherwise `401 {"error":"unauthorized"}`. A malformed `{id}` (not
//! exactly 9 ASCII digits) is `400 {"error":"bad_id"}`. All responses are
//! JSON with `Cache-Control: no-store`. Admin requests are admitted by the
//! same per-IP connection limits as everything else on the listener.
//!
//! [`ServerConfig::admin_token`]: crate::ServerConfig::admin_token

use std::fmt;
use std::sync::Arc;

use kr_proto::PeerId;
use serde::Serialize;

use crate::Shared;
use crate::bindings::{Unbind, now_ms};
use crate::ratelimit::lock;
use crate::stats::get;

/// Path prefix of the admin API.
pub const ADMIN_PREFIX: &str = "/v1/admin";

/// The admin API's bearer token. Only its BLAKE3 digest is kept; `Debug`
/// never shows it.
#[derive(Clone)]
pub struct AdminToken {
    digest: blake3::Hash,
}

/// Why a configured admin token was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdminTokenError {
    #[error("must be at least {min} characters, got {len}", min = AdminToken::MIN_LEN)]
    TooShort { len: usize },
    #[error("may only contain visible ASCII characters (no spaces or control characters)")]
    InvalidCharacters,
}

impl AdminToken {
    /// Shortest token accepted.
    pub const MIN_LEN: usize = 32;

    /// Check and store a token: at least [`MIN_LEN`](Self::MIN_LEN)
    /// characters, visible ASCII only (it travels in an HTTP header).
    pub fn new(token: &str) -> Result<Self, AdminTokenError> {
        let len = token.chars().count();
        if len < Self::MIN_LEN {
            return Err(AdminTokenError::TooShort { len });
        }
        if !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(AdminTokenError::InvalidCharacters);
        }
        Ok(Self {
            digest: blake3::hash(token.as_bytes()),
        })
    }

    /// Constant-time check of a presented token: digests are compared with
    /// `blake3::Hash`'s constant-time `==`, and hashing first hides the length.
    pub(crate) fn matches(&self, presented: &str) -> bool {
        blake3::hash(presented.as_bytes()) == self.digest
    }
}

impl fmt::Debug for AdminToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AdminToken(<redacted>)")
    }
}

/// `true` for paths in the admin namespace (`/v1/admin` and below).
pub(crate) fn is_admin_path(path: &str) -> bool {
    path.strip_prefix(ADMIN_PREFIX)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The parts of an HTTP request the admin API looks at.
pub(crate) struct Request<'a> {
    pub method: &'a str,
    /// Path without the query string.
    pub path: &'a str,
    /// Values of every `Authorization` header.
    pub authorization: Vec<&'a [u8]>,
}

/// An admin response (always JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Response {
    pub status: u16,
    /// JSON body; `None` for `204`.
    pub body: Option<String>,
    /// Extra header lines, each ending in CRLF.
    pub headers: &'static str,
}

impl Response {
    fn json<T: Serialize>(status: u16, body: &T) -> Self {
        match serde_json::to_string(body) {
            Ok(body) => Self {
                status,
                body: Some(body),
                headers: "",
            },
            Err(_) => Self::error(500, "internal"),
        }
    }

    /// `{"error":"<code>"}` with `status`.
    pub fn error(status: u16, code: &str) -> Self {
        #[derive(Serialize)]
        struct ErrorBody<'a> {
            error: &'a str,
        }
        Self {
            status,
            body: Some(serde_json::to_string(&ErrorBody { error: code }).unwrap_or_default()),
            headers: "",
        }
    }

    fn no_content() -> Self {
        Self {
            status: 204,
            body: None,
            headers: "",
        }
    }

    fn with_headers(self, headers: &'static str) -> Self {
        Self { headers, ..self }
    }

    /// The full HTTP/1.1 response; the connection is closed after it.
    pub fn to_http(&self) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\n",
            self.status,
            reason(self.status)
        );
        if let Some(body) = &self.body {
            out.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        out.push_str("Cache-Control: no-store\r\nConnection: close\r\n");
        out.push_str(self.headers);
        out.push_str("\r\n");
        if let Some(body) = &self.body {
            out.push_str(body);
        }
        out.into_bytes()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// Answer one authenticated-or-not admin request. `token` is the configured token.
pub(crate) async fn handle(
    shared: &Arc<Shared>,
    token: &AdminToken,
    req: &Request<'_>,
) -> Response {
    if !bearer(&req.authorization).is_some_and(|t| token.matches(t)) {
        tracing::debug!(method = req.method, "admin request without a valid token");
        return Response::error(401, "unauthorized").with_headers("WWW-Authenticate: Bearer\r\n");
    }
    let rest = req.path.strip_prefix(ADMIN_PREFIX).unwrap_or_default();
    tracing::debug!(method = req.method, route = rest, "admin request");
    if rest == "/stats" {
        return match req.method {
            "GET" => stats(shared),
            _ => method_not_allowed("Allow: GET\r\n"),
        };
    }
    if let Some(id) = rest.strip_prefix("/ids/") {
        if !matches!(req.method, "GET" | "DELETE") {
            return method_not_allowed("Allow: GET, DELETE\r\n");
        }
        let Some(peer) = parse_id(id) else {
            return Response::error(400, "bad_id");
        };
        return match req.method {
            "GET" => lookup(shared, id, peer),
            _ => release(shared, peer).await,
        };
    }
    Response::error(404, "not_found")
}

fn method_not_allowed(allow: &'static str) -> Response {
    Response::error(405, "method_not_allowed").with_headers(allow)
}

/// The token of an `Authorization: Bearer <token>` header (exactly one such header).
fn bearer<'a>(values: &[&'a [u8]]) -> Option<&'a str> {
    let [value] = values else {
        return None;
    };
    let value = std::str::from_utf8(value).ok()?.trim();
    let (scheme, token) = value.split_once([' ', '\t'])?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|t| !t.is_empty())
}

/// `Some(peer)` for exactly 9 ASCII digits; the inner `None` is a
/// well-formed number that can never be an ID (leading zero), so it is never bound.
fn parse_id(id: &str) -> Option<Option<PeerId>> {
    if id.len() != 9 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(id.parse().ok().and_then(PeerId::new))
}

/// Short key fingerprint: the first 8 lowercase hex digits of BLAKE3(key),
/// i.e. the start of `kr_net::fingerprint_of` (shown in the app) without the space.
fn key_fingerprint(key: &[u8; 32]) -> String {
    blake3::hash(key).as_bytes()[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Serialize)]
struct StatsBody {
    version: &'static str,
    started_at: u64,
    online: u64,
    sockets: u64,
    relays_active: u64,
    relays_total: u64,
    relay_bytes_total: u64,
    connects_total: u64,
    refused: Refused,
    bindings: u64,
}

#[derive(Serialize)]
struct Refused {
    rate_limited: u64,
    id_conflict: u64,
    server_full: u64,
    target_offline: u64,
}

fn stats(shared: &Shared) -> Response {
    let s = &shared.stats;
    let online = lock(&shared.registry).len() as u64;
    let bindings = shared.bindings.live_len(now_ms()) as u64;
    Response::json(
        200,
        &StatsBody {
            version: env!("CARGO_PKG_VERSION"),
            started_at: s.started_at_ms,
            online,
            sockets: get(&s.sockets),
            relays_active: get(&s.relays_active),
            relays_total: get(&s.relays_total),
            relay_bytes_total: get(&s.relay_bytes_total),
            connects_total: get(&s.connects_total),
            refused: Refused {
                rate_limited: get(&s.refused_rate_limited),
                id_conflict: get(&s.refused_id_conflict),
                server_full: get(&s.refused_server_full),
                target_offline: get(&s.refused_target_offline),
            },
            bindings,
        },
    )
}

#[derive(Serialize)]
struct IdBody<'a> {
    id: &'a str,
    bound: bool,
    online: bool,
    seen: Option<u64>,
    key: Option<String>,
}

/// `id` is the 9 digits as requested; `peer` the parsed ID (if it can be one).
fn lookup(shared: &Shared, id: &str, peer: Option<PeerId>) -> Response {
    let binding = peer.and_then(|p| shared.bindings.get(p, now_ms()));
    let registered = peer.is_some_and(|p| lock(&shared.registry).contains_key(&p));
    Response::json(
        200,
        &IdBody {
            id,
            bound: binding.is_some(),
            online: registered || binding.is_some_and(|b| b.online),
            seen: binding.map(|b| b.last_seen_ms),
            key: binding.map(|b| key_fingerprint(&b.key)),
        },
    )
}

async fn release(shared: &Arc<Shared>, peer: Option<PeerId>) -> Response {
    let Some(id) = peer else {
        return Response::error(404, "not_bound");
    };
    // Never kick a connected device. (The store checks again under its lock,
    // which is what makes a racing registration safe.)
    if lock(&shared.registry).contains_key(&id) {
        return Response::error(409, "online");
    }
    let store = shared.bindings.clone();
    let result = tokio::task::spawn_blocking(move || {
        let result = store.unbind(id, now_ms());
        if matches!(result, Ok(Unbind::Removed)) {
            // Logged on the blocking thread, outside the request's span, so
            // the line carries the ID but no client address.
            tracing::info!(%id, "ID binding released by admin");
        }
        result
    })
    .await;
    match result {
        Ok(Ok(Unbind::Removed)) => Response::no_content(),
        Ok(Ok(Unbind::NotBound)) => Response::error(404, "not_bound"),
        Ok(Ok(Unbind::Online)) => Response::error(409, "online"),
        Ok(Err(e)) => {
            tracing::error!(error = %e, "could not persist an ID release; binding kept");
            Response::error(500, "storage")
        }
        Err(e) => {
            tracing::error!(error = %e, "ID release task failed");
            Response::error(500, "internal")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn token_rules_and_constant_time_match() {
        assert_eq!(
            AdminToken::new(&TOKEN[..31]).unwrap_err(),
            AdminTokenError::TooShort { len: 31 }
        );
        assert_eq!(
            AdminToken::new("").unwrap_err(),
            AdminTokenError::TooShort { len: 0 }
        );
        assert_eq!(
            AdminToken::new(&format!("{TOKEN} x")).unwrap_err(),
            AdminTokenError::InvalidCharacters
        );
        assert_eq!(
            AdminToken::new(&format!("{TOKEN}é")).unwrap_err(),
            AdminTokenError::InvalidCharacters
        );
        let token = AdminToken::new(TOKEN).unwrap();
        assert!(token.matches(TOKEN));
        assert!(!token.matches(&TOKEN[..31]));
        assert!(!token.matches(&format!("{TOKEN}0")));
        assert!(!token.matches(""));
        let debug = format!("{token:?}");
        assert!(
            !debug.contains(TOKEN) && debug.contains("redacted"),
            "{debug}"
        );
        assert_eq!(
            AdminTokenError::TooShort { len: 3 }.to_string(),
            "must be at least 32 characters, got 3"
        );
    }

    #[test]
    fn bearer_header_parsing() {
        assert_eq!(bearer(&[b"Bearer abc"]), Some("abc"));
        assert_eq!(bearer(&[b"bearer   abc  "]), Some("abc"));
        assert_eq!(bearer(&[b"BEARER\tabc"]), Some("abc"));
        assert_eq!(bearer(&[]), None);
        assert_eq!(bearer(&[b"Bearer"]), None);
        assert_eq!(bearer(&[b"Bearer "]), None);
        assert_eq!(bearer(&[b"Basic abc"]), None);
        assert_eq!(bearer(&[b"abc"]), None);
        assert_eq!(bearer(&[b"Bearer \xff"]), None);
        // Two Authorization headers are ambiguous: refused.
        assert_eq!(bearer(&[b"Bearer abc", b"Bearer abc"]), None);
    }

    #[test]
    fn id_parsing() {
        assert_eq!(
            parse_id("123456789"),
            Some(Some(PeerId::new(123_456_789).unwrap()))
        );
        // Nine digits, but not a possible ID: well-formed, never bound.
        assert_eq!(parse_id("012345678"), Some(None));
        for bad in [
            "",
            "12345678",
            "1234567890",
            "12345678a",
            "+12345678",
            "123 45678",
        ] {
            assert_eq!(parse_id(bad), None, "{bad:?}");
        }
        assert_eq!(parse_id("١٢٣٤٥٦٧٨٩"), None); // non-ASCII digits
    }

    #[test]
    fn admin_paths() {
        for p in [
            "/v1/admin",
            "/v1/admin/",
            "/v1/admin/stats",
            "/v1/admin/ids/1",
        ] {
            assert!(is_admin_path(p), "{p}");
        }
        for p in [
            "/v1/administrator",
            "/v1/adminx/stats",
            "/v1/rendezvous",
            "/health",
            "/",
        ] {
            assert!(!is_admin_path(p), "{p}");
        }
    }

    #[test]
    fn key_fingerprint_matches_the_app_fingerprint() {
        let key = [7u8; 32];
        let fp = key_fingerprint(&key);
        assert_eq!(fp.len(), 8);
        assert!(
            fp.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        let app = kr_net::fingerprint_of(&key)
            .replace(' ', "")
            .to_ascii_lowercase();
        assert_eq!(&app[..8], fp);
    }

    #[test]
    fn http_rendering() {
        let r = Response::error(401, "unauthorized").with_headers("WWW-Authenticate: Bearer\r\n");
        let http = String::from_utf8(r.to_http()).unwrap();
        assert_eq!(
            http,
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 24\r\n\
             Cache-Control: no-store\r\nConnection: close\r\nWWW-Authenticate: Bearer\r\n\r\n\
             {\"error\":\"unauthorized\"}"
        );
        let http = String::from_utf8(Response::no_content().to_http()).unwrap();
        assert_eq!(
            http,
            "HTTP/1.1 204 No Content\r\nContent-Type: application/json\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n"
        );
    }
}
