//! Client <-> rendezvous server messages, plus the relay hello.
//!
//! Flow (see docs/ARCHITECTURE.md for the sequence diagram):
//! 1. Client opens TCP to the rendezvous port (or a WebSocket to
//!    [`crate::WS_RENDEZVOUS_PATH`]; the same length-delimited frames then
//!    travel inside binary WebSocket messages); server sends [`ServerMsg::Hello`]
//!    with a random challenge.
//! 2. Client answers [`ClientMsg::Register`] with its ed25519 public key and a
//!    signature over `challenge`. Server derives the [`PeerId`] from the key and
//!    replies [`ServerMsg::Registered`].
//! 3. The connection stays open as a control channel (Ping/Pong every 15 s).
//! 4. Viewer sends [`ClientMsg::Connect`]; server mints a relay token and sends
//!    [`ServerMsg::Incoming`] to the host and [`ServerMsg::ConnectReady`] to the
//!    viewer. Both dial the relay port and send [`RelayHello`]. The relay pairs
//!    the two sockets by token and then blindly pipes bytes.
//! 5. Peers run a Noise XX handshake through the relay (E2E encrypted) and bind
//!    it to their ed25519 identities (see `session::SessionMsg::Identity`).

use serde::{Deserialize, Serialize};

use crate::PeerId;

pub type PublicKey = [u8; 32];
/// Opaque random token pairing two relay sockets.
pub type RelayToken = [u8; 16];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// Answer to `ServerMsg::Hello`. `signature` = ed25519 sig over the challenge (64 bytes).
    Register {
        version: u16,
        public_key: PublicKey,
        signature: Vec<u8>,
    },
    /// Ask the server to broker a session with `target`.
    Connect { request_id: u32, target: PeerId },
    Ping { nonce: u64 },
    Pong { nonce: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    Hello { version: u16, challenge: [u8; 32] },
    Registered { id: PeerId },
    /// Sent to the host: someone wants to connect. The host decides
    /// (accept prompt / password) only after the E2E channel is up.
    Incoming {
        from: PeerId,
        from_public_key: PublicKey,
        token: RelayToken,
        relay: RelayAddr,
    },
    /// Sent to the viewer: target is online, dial the relay with this token.
    ConnectReady {
        request_id: u32,
        target_public_key: PublicKey,
        token: RelayToken,
        relay: RelayAddr,
    },
    ConnectFailed { request_id: u32, reason: ConnectFailure },
    Error { code: ErrorCode, message: String },
    Ping { nonce: u64 },
    Pong { nonce: u64 },
}

/// Where to dial the relay, including the transport (protocol version 2).
///
/// The relay only splices bytes, so the two peers of one session may use
/// different transports (e.g. host on TCP, viewer on WebSocket).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayAddr {
    /// Raw TCP. `host` empty means "the IP the client used for the rendezvous server".
    Tcp { host: String, port: u16 },
    /// WebSocket: `wss://host[:port]/path` (TLS) or `ws://...` (plain). Empty
    /// means "the client's own rendezvous base URL + [`crate::WS_RELAY_PATH`]";
    /// only valid for clients that reached the rendezvous over WebSocket.
    WebSocket { url: String },
}

impl RelayAddr {
    /// Raw TCP relay address.
    pub fn tcp(host: impl Into<String>, port: u16) -> Self {
        RelayAddr::Tcp {
            host: host.into(),
            port,
        }
    }

    /// WebSocket relay URL.
    pub fn websocket(url: impl Into<String>) -> Self {
        RelayAddr::WebSocket { url: url.into() }
    }
}

impl std::fmt::Display for RelayAddr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RelayAddr::Tcp { host, port } if host.contains(':') && !host.starts_with('[') => {
                write!(f, "[{host}]:{port}")
            }
            RelayAddr::Tcp { host, port } => write!(f, "{host}:{port}"),
            RelayAddr::WebSocket { url } if url.is_empty() => {
                f.write_str("<same WebSocket server>")
            }
            RelayAddr::WebSocket { url } => f.write_str(url),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectFailure {
    PeerOffline,
    PeerNotFound,
    SelfConnect,
    RateLimited,
    ServerBusy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    VersionMismatch,
    BadSignature,
    IdConflict,
    NotRegistered,
    Malformed,
    Internal,
}

/// First (and only) framed message a client sends on a relay socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayHello {
    pub version: u16,
    pub token: RelayToken,
    pub role: RelayRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayRole {
    /// The viewer (Noise initiator).
    Initiator,
    /// The host being controlled (Noise responder).
    Responder,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_addr_roundtrip_and_display() {
        for relay in [
            RelayAddr::tcp("", 47801),
            RelayAddr::tcp("relay.example.org", 9000),
            RelayAddr::websocket(""),
            RelayAddr::websocket("wss://remote.example.org/v1/relay"),
        ] {
            let msg = ServerMsg::ConnectReady {
                request_id: 7,
                target_public_key: [1; 32],
                token: [2; 16],
                relay: relay.clone(),
            };
            let back: ServerMsg = crate::decode(&crate::encode(&msg).unwrap()).unwrap();
            assert_eq!(back, msg);
        }
        assert_eq!(RelayAddr::tcp("::1", 5).to_string(), "[::1]:5");
        assert_eq!(RelayAddr::tcp("h", 5).to_string(), "h:5");
        assert_eq!(
            RelayAddr::websocket("wss://h/v1/relay").to_string(),
            "wss://h/v1/relay"
        );
    }
}
