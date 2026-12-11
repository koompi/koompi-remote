//! KOOMPI Remote wire protocol.
//!
//! This crate is the single source of truth for every message that crosses a
//! process boundary:
//!
//! * [`rendezvous`] — client <-> rendezvous server control channel (raw TCP, or
//!   WebSocket: `ws://`, or `wss://` with TLS from a proxy) and the relay hello.
//! * [`session`] — peer <-> peer messages. These only ever travel inside the
//!   end-to-end encrypted Noise channel; the relay/server can never read them.
//!
//! Encoding: every message is serialized with `postcard` and sent as a
//! length-delimited frame (u32 big-endian length prefix, see [`MAX_FRAME_LEN`]).
//! Inside the encrypted channel, `kr-net` is responsible for fragmenting
//! messages larger than a single Noise transport message (65 535 bytes).
//!
//! Compatibility rule: append new enum variants at the END only, never reorder
//! or remove — postcard encodes variants by index.

pub mod id;
pub mod rendezvous;
pub mod session;

pub use id::PeerId;

/// Bumped on any breaking change to the wire format.
///
/// * 1: initial.
/// * 2: [`rendezvous::RelayAddr`] names its transport (raw TCP or WebSocket URL).
pub const PROTOCOL_VERSION: u16 = 2;

/// Default TCP port of the rendezvous (signalling) service.
pub const DEFAULT_RENDEZVOUS_PORT: u16 = 47800;
/// Default TCP port of the relay service.
pub const DEFAULT_RELAY_PORT: u16 = 47801;

/// WebSocket path (below the server's base URL) of the rendezvous channel.
pub const WS_RENDEZVOUS_PATH: &str = "/v1/rendezvous";
/// WebSocket path (below the server's base URL) of the relay.
pub const WS_RELAY_PATH: &str = "/v1/relay";
/// Plain HTTP health check on the WebSocket listener (`200 ok`).
pub const WS_HEALTH_PATH: &str = "/health";

/// Upper bound for one length-delimited frame on the wire (16 MiB).
pub const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("encode error: {0}")]
    Encode(postcard::Error),
    #[error("decode error: {0}")]
    Decode(postcard::Error),
}

/// Serialize any protocol message to bytes (postcard).
pub fn encode<T: serde::Serialize>(msg: &T) -> Result<Vec<u8>, ProtoError> {
    postcard::to_stdvec(msg).map_err(ProtoError::Encode)
}

/// Deserialize any protocol message from bytes (postcard).
pub fn decode<'a, T: serde::Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProtoError> {
    postcard::from_bytes(bytes).map_err(ProtoError::Decode)
}
