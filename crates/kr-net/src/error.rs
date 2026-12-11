//! Error type for everything in `kr-net`.

use std::path::PathBuf;

use kr_proto::rendezvous::{ConnectFailure, ErrorCode};

/// All errors produced by `kr-net`.
///
/// Marked `#[non_exhaustive]`: match the variants you care about and keep a
/// wildcard arm for the rest.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NetError {
    /// Socket or file-system error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The identity file exists but could not be used (corrupt, wrong format...).
    /// It is never silently overwritten, because that would change the device's ID.
    #[error("identity file {path}: {reason}")]
    IdentityFile { path: PathBuf, reason: String },

    /// `host[:port]` or `wss://host[:port][/base]` could not be parsed.
    #[error("invalid server address {0:?}")]
    InvalidAddress(String),

    /// The remote side violated the protocol (unexpected or malformed message).
    #[error("protocol error: {0}")]
    Protocol(String),

    /// Postcard encode/decode failure.
    #[error("encoding error: {0}")]
    Encoding(#[from] kr_proto::ProtoError),

    /// Noise handshake or transport failure (including failed decryption,
    /// i.e. tampered or corrupted ciphertext).
    #[error("noise error: {0}")]
    Noise(String),

    /// The rendezvous client is not registered with the server right now.
    #[error("not connected to the rendezvous server")]
    NotConnected,

    /// The rendezvous connection was lost while a request was in flight.
    #[error("connection to the rendezvous server was lost")]
    Disconnected,

    /// The rendezvous client task has stopped (all handles dropped or `shutdown()` called).
    #[error("rendezvous client has shut down")]
    Shutdown,

    /// The server answered with `ServerMsg::Error`.
    #[error("server error {code:?}: {message}")]
    Server { code: ErrorCode, message: String },

    /// The server refused to broker a connection (`ServerMsg::ConnectFailed`).
    #[error("connect failed: {0:?}")]
    ConnectFailed(ConnectFailure),

    /// An operation did not complete in time. The string names the operation.
    #[error("timed out: {0}")]
    Timeout(&'static str),

    /// The peer authenticated with an ed25519 key other than the one the
    /// rendezvous server reported for it (possible man-in-the-middle).
    #[error("peer identity key does not match the expected key")]
    IdentityMismatch,

    /// The peer's identity signature over the Noise handshake hash is invalid.
    #[error("peer identity signature is invalid")]
    BadSignature,

    /// A session message is larger than [`crate::MAX_SESSION_MSG_LEN`].
    #[error("message of {0} bytes exceeds the size limit")]
    MessageTooLarge(usize),

    /// The rendezvous server offered a relay host that is neither the
    /// rendezvous server itself nor in `RendezvousConfig::relay_allowlist`.
    #[error("relay host {0:?} is not allowed")]
    RelayNotAllowed(String),

    /// A length-delimited frame exceeded the limit for this stream.
    #[error("frame of {0} bytes exceeds the size limit")]
    FrameTooLarge(usize),

    /// The secure channel is closed (peer went away or a write failed earlier).
    #[error("secure channel closed")]
    ChannelClosed,

    /// TLS failure on a `wss://` connection (handshake, certificate, ...).
    #[error("TLS error: {0}")]
    Tls(String),

    /// WebSocket handshake or protocol failure (e.g. the server answered
    /// HTTP 404 instead of upgrading).
    #[error("WebSocket error: {0}")]
    WebSocket(String),
}

impl NetError {
    pub(crate) fn noise(e: snow::Error) -> Self {
        NetError::Noise(e.to_string())
    }
}

/// OS randomness failure is reported as an I/O error.
pub(crate) fn rng_error(e: getrandom::Error) -> NetError {
    NetError::Io(std::io::Error::other(format!(
        "OS random number generator failed: {e}"
    )))
}
