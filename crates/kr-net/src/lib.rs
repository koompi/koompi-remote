//! KOOMPI Remote client networking: device identity, rendezvous client, relay
//! dialer and the end-to-end encrypted session channel.
//!
//! # Overview
//!
//! ```text
//!  Identity::load_or_create(path)          ed25519 key, PeerId = from_key_digest(BLAKE3(pubkey))
//!        │
//!  spawn_rendezvous(server, identity)      background task: register, keepalive, reconnect
//!        │                                  ├─ RendezvousEvent::Status(NetStatus)
//!        │                                  ├─ RendezvousEvent::Incoming(IncomingOffer)   (host side)
//!        │                                  └─ RendezvousEvent::ServerError { .. }
//!        │
//!  handle.connect(target) ─▶ ConnectOffer  (viewer side)
//!        │
//!  open_viewer_channel(&offer, &identity)  relay dial + Noise XX + identity binding
//!  open_host_channel(&incoming, &identity)
//!        │
//!  SecureChannel ─ split() ─▶ (SessionSender: Clone, SessionReceiver)
//! ```
//!
//! # Public API
//!
//! ```ignore
//! // identity
//! impl Identity {
//!     pub fn load_or_create(path: &Path) -> Result<Identity, NetError>;
//!     pub fn generate() -> Result<Identity, NetError>;                  // in-memory (tests)
//!     pub fn from_secret_bytes(secret: &[u8; 32]) -> Identity;
//!     pub fn public_key(&self) -> [u8; 32];
//!     pub fn peer_id(&self) -> PeerId;
//!     pub fn fingerprint(&self) -> String;                              // "3F2A 91C0 ..." (128-bit)
//!     pub fn sign_register_challenge(&self, challenge: &[u8; 32]) -> [u8; 64];
//! }
//! pub fn peer_id_for_key(public_key: &[u8; 32]) -> PeerId;
//! pub fn fingerprint_of(public_key: &[u8; 32]) -> String;
//!
//! // rendezvous
//! pub enum NetStatus { Offline, Connecting, Online(PeerId) }
//! pub struct IncomingOffer { pub from: PeerId, pub from_public_key: [u8; 32], pub token: RelayToken, pub relay: RelayAddr }
//! pub struct ConnectOffer  { pub target: PeerId, pub target_public_key: [u8; 32], pub token: RelayToken, pub relay: RelayAddr }
//! #[non_exhaustive]
//! pub enum RendezvousEvent { Status(NetStatus), Incoming(IncomingOffer), ServerError { code: ErrorCode, message: String } }
//! pub fn spawn_rendezvous(server: String, identity: Arc<Identity>)
//!     -> (RendezvousHandle, tokio::sync::mpsc::Receiver<RendezvousEvent>);
//! pub fn spawn_rendezvous_with(server: String, identity: Arc<Identity>, config: RendezvousConfig)
//!     -> (RendezvousHandle, tokio::sync::mpsc::Receiver<RendezvousEvent>);
//! impl RendezvousHandle {                                               // Clone
//!     pub async fn connect(&self, target: PeerId) -> Result<ConnectOffer, NetError>;
//!     pub fn set_server(&self, server: String);
//!     pub fn status(&self) -> NetStatus;
//!     pub fn status_watch(&self) -> tokio::sync::watch::Receiver<NetStatus>;
//!     pub fn shutdown(&self);
//! }
//! pub fn parse_server_addr(server: &str) -> Result<(String, u16), NetError>;   // host + port of either form
//! pub struct RendezvousConfig { /* backoff_*, ping_*, *_timeout, */ pub relay_allowlist: Vec<String>, .. }
//! pub fn relay_host_allowed(relay_host: &str, server_host: &str, server_ip: IpAddr, allowlist: &[String]) -> bool;
//!                                                                       // relay_host: TCP host or ws(s):// URL
//!
//! // transports (module `transport`)
//! pub enum ServerAddr { Tcp { host, port }, WebSocket { tls, host, port, path } }
//! impl ServerAddr {
//!     pub fn parse(s: &str) -> Result<ServerAddr, NetError>;            // "host[:port]" | "wss://host[:port][/base]" | "ws://.."
//!     pub fn host(&self) -> &str; pub fn port(&self) -> u16; pub fn is_websocket(&self) -> bool; pub fn is_tls(&self) -> bool;
//!     pub fn rendezvous_url(&self) -> Option<String>; pub fn relay_url(&self) -> Option<String>;
//! }                                                                      // Display = canonical form
//! pub struct Transport;                                                  // AsyncRead + AsyncWrite: TCP | ws | wss
//! pub struct WsStream<S>;                                                // WebSocket -> byte stream, with keep-alive pings
//! pub fn ws_config() -> WebSocketConfig; pub fn tls_client_config() -> Result<Arc<rustls::ClientConfig>, NetError>;
//!
//! // secure channel
//! pub async fn open_viewer_channel(offer: &ConnectOffer, identity: &Identity) -> Result<SecureChannel, NetError>;
//! pub async fn open_host_channel(offer: &IncomingOffer, identity: &Identity) -> Result<SecureChannel, NetError>;
//! pub async fn open_viewer_channel_with(offer: &ConnectOffer, identity: &Identity, options: ChannelOptions)
//!     -> Result<SecureChannel, NetError>;
//! pub async fn open_host_channel_with(offer: &IncomingOffer, identity: &Identity, options: ChannelOptions)
//!     -> Result<SecureChannel, NetError>;
//! pub struct ChannelOptions { pub max_message_len: usize }              // Default: MAX_SESSION_MSG_LEN
//! impl SecureChannel {
//!     pub fn split(self) -> (SessionSender, SessionReceiver);
//!     pub fn peer_public_key(&self) -> [u8; 32];
//!     pub fn peer_id(&self) -> PeerId;
//!     pub async fn send(&self, msg: &SessionMsg) -> Result<(), NetError>;
//!     pub async fn recv(&mut self) -> Result<Option<SessionMsg>, NetError>;
//!     pub fn set_max_message_len(&self, len: usize);                    // receive limit, see below
//!     pub fn max_message_len(&self) -> usize;
//! }
//! impl SessionSender {                                                  // Clone
//!     pub async fn send(&self, msg: &SessionMsg) -> Result<(), NetError>;
//!     pub fn peer_public_key(&self) -> [u8; 32];
//!     pub fn is_closed(&self) -> bool;
//!     pub async fn closed(&self);
//! }
//! impl SessionReceiver {
//!     pub async fn recv(&mut self) -> Result<Option<SessionMsg>, NetError>;   // cancel-safe
//!     pub fn peer_public_key(&self) -> [u8; 32];
//!     pub fn set_max_message_len(&self, len: usize);
//!     pub fn max_message_len(&self) -> usize;
//! }
//!
//! // lower level (tests, future direct transports)
//! pub async fn dial_relay(relay: &RelayAddr, token: &RelayToken, role: RelayRole) -> Result<Transport, NetError>;
//! pub async fn establish_channel<S>(stream: S, role: ChannelRole, identity: &Identity,
//!     expected_peer_key: &[u8; 32], token: &RelayToken) -> Result<SecureChannel, NetError>;
//! pub async fn establish_channel_with<S>(.., options: ChannelOptions) -> Result<SecureChannel, NetError>;
//! ```
//!
//! # Usage
//!
//! ```no_run
//! # async fn demo() -> Result<(), kr_net::NetError> {
//! use std::sync::Arc;
//! use kr_net::{Identity, RendezvousEvent, spawn_rendezvous, open_viewer_channel, open_host_channel};
//! use kr_net::SessionMsg;
//!
//! let identity = Arc::new(Identity::load_or_create("/path/to/identity.key".as_ref())?);
//! let (rdv, mut events) = spawn_rendezvous("relay.example.org".into(), identity.clone());
//!
//! // Host side: react to incoming offers.
//! let host_identity = identity.clone();
//! tokio::spawn(async move {
//!     while let Some(ev) = events.recv().await {
//!         if let RendezvousEvent::Incoming(offer) = ev {
//!             let id = host_identity.clone();
//!             tokio::spawn(async move {
//!                 let channel = open_host_channel(&offer, &id).await?;
//!                 let (tx, mut rx) = channel.split();
//!                 while let Some(msg) = rx.recv().await? { /* session state machine */ let _ = (&tx, msg); }
//!                 Ok::<_, kr_net::NetError>(())
//!             });
//!         }
//!     }
//! });
//!
//! // Viewer side.
//! let offer = rdv.connect("123 456 789".parse().expect("valid id")).await?;
//! let channel = open_viewer_channel(&offer, &identity).await?;
//! let (tx, mut rx) = channel.split();
//! tx.send(&SessionMsg::Chat { text: "hi".into() }).await?;
//! let _reply = rx.recv().await?;
//! # Ok(()) }
//! ```
//!
//! # Behaviour notes
//!
//! * **Rendezvous**: challenge/response registration (`REGISTER_CONTEXT ||
//!   challenge` is signed), ping every 15 s, connection declared dead after
//!   45 s of silence, reconnect back-off 1 s → 30 s (×2, ±20 % jitter, reset
//!   after a successful registration). `connect()` fails fast with
//!   `NotConnected` while not `Online`, times out after 15 s, and checks that
//!   the key the server reports hashes to the requested `PeerId`.
//! * **Secure channel**: Noise `Noise_XX_25519_ChaChaPoly_BLAKE2s`, prologue
//!   bound to the relay token, then both sides exchange
//!   `SessionMsg::Identity` = ed25519 signature over
//!   `CHANNEL_BINDING_CONTEXT || role || handshake_hash`; a key different from
//!   the rendezvous-reported one fails with [`NetError::IdentityMismatch`].
//!   Opening (dial + pairing + handshake) is bounded by [`CHANNEL_OPEN_TIMEOUT`].
//! * **Framing**: u32 BE length + Noise message (≤ 65 535 B). Session messages
//!   are fragmented into ≤ 65 519-byte plaintext chunks (1 flag byte + data)
//!   and reassembled, up to [`MAX_SESSION_MSG_LEN`] (64 MiB) per message.
//!   Callers only see whole `SessionMsg`s. The peer's identity message is
//!   capped at [`PRE_IDENTITY_MAX_LEN`] (64 KiB).
//! * **Receive limit**: `set_max_message_len` (or `ChannelOptions` at open)
//!   bounds incoming messages; default 64 MiB, clamped to that maximum. The
//!   reader buffers at most the limit plus one chunk. When a message outgrows
//!   the limit, the reader waits until the consumer has handled every message
//!   delivered before it, so a limit raised while handling message N applies
//!   to message N+1 even if N+1 was already in flight. If the limit is still
//!   too small then, `recv()` returns `Err(MessageTooLarge(n))` once and the
//!   channel is **closed** (later calls return `Ok(None)`).
//! * **Transports**: the server address is `host[:port]` (raw TCP) or
//!   `wss://host[:port][/base]` (WebSocket over TLS, rustls + Mozilla roots;
//!   `ws://` for plain LAN/tests). WebSocket connections send pings every
//!   [`WS_PING_INTERVAL`] (25 s) so proxies with idle timeouts keep them open.
//!   The Noise channel runs unchanged over any transport ([`Transport`]).
//! * **Relay address**: [`RelayAddr::Tcp`] or [`RelayAddr::WebSocket`]. A
//!   relay host named by the server (TCP host or URL host) is only dialled if
//!   it is empty (= the rendezvous server, same transport), the rendezvous
//!   host/IP itself, or listed in `RendezvousConfig::relay_allowlist`;
//!   otherwise `connect()` fails with [`NetError::RelayNotAllowed`] and
//!   incoming offers are dropped. A client registered over `wss://` only
//!   dials `wss://` relays (no TLS downgrade).
//! * **Tasks**: each channel runs one writer task (serialises all senders;
//!   messages are never interleaved) and one reader task. Session-level
//!   keepalive (`SessionMsg::Ping` every 5 s) is the caller's job.

mod channel;
mod error;
pub mod framing;
mod identity;
mod relay;
mod rendezvous;
pub mod transport;

pub use channel::{
    ChannelOptions, ChannelRole, MAX_CHUNK_PLAINTEXT, MAX_SESSION_MSG_LEN, NOISE_MAX_MSG_LEN,
    NOISE_PARAMS, PRE_IDENTITY_MAX_LEN, SecureChannel, SessionReceiver, SessionSender,
    WRITE_STALL_TIMEOUT, establish_channel, establish_channel_with,
};
pub use error::NetError;
pub use identity::{
    CHANNEL_BINDING_CONTEXT, Identity, REGISTER_CONTEXT, fingerprint_of, peer_id_for_key,
    verify_register_signature,
};
pub use relay::{
    CHANNEL_OPEN_TIMEOUT, RELAY_DIAL_TIMEOUT, dial_relay, open_host_channel,
    open_host_channel_with, open_viewer_channel, open_viewer_channel_with,
};
pub use rendezvous::{
    ConnectOffer, IncomingOffer, NetStatus, RendezvousConfig, RendezvousEvent, RendezvousHandle,
    parse_server_addr, relay_host_allowed, spawn_rendezvous, spawn_rendezvous_with,
};
pub use transport::{ServerAddr, Transport, WS_PING_INTERVAL, WsStream};

// Re-exports of the wire types that appear in this crate's API.
pub use kr_proto::PeerId;
pub use kr_proto::rendezvous::{ConnectFailure, ErrorCode, RelayAddr, RelayRole, RelayToken};
pub use kr_proto::session::SessionMsg;
