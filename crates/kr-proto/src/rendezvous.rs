//! Client <-> rendezvous server messages, plus the relay hello.
//!
//! Flow (see docs/ARCHITECTURE.md for the sequence diagram):
//! 1. Client opens TCP to the rendezvous port; server sends [`ServerMsg::Hello`]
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

/// Where to dial the relay. `host` empty means "same host as the rendezvous server".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayAddr {
    pub host: String,
    pub port: u16,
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
