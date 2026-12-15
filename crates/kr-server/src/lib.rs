//! KOOMPI Remote rendezvous + relay server (library part, so tests can run it
//! in-process; the `kr-server` binary is a thin CLI wrapper).
//!
//! * **Rendezvous** (TCP, default :47800): challenge/response registration,
//!   in-memory registry `PeerId -> control connection`, `Connect` brokering
//!   (mints a 16-byte relay token, sends `Incoming` to the host and
//!   `ConnectReady` to the viewer).
//! * **Relay** (TCP, default :47801): reads exactly one `RelayHello`, pairs an
//!   `Initiator` and a `Responder` presenting the same server-minted token
//!   (30 s pairing timeout), then pipes bytes blindly (5 min idle timeout,
//!   optional byte quota / rate / max duration). It only ever sees Noise ciphertext.
//! * **WebSocket** (optional, plain HTTP, e.g. :8080 behind an HTTPS proxy):
//!   `GET /v1/rendezvous` and `GET /v1/relay` upgrade to WebSocket and then
//!   carry exactly the bytes of the TCP services (same handlers); `GET /health`
//!   answers `200 ok`. The relay pairs sockets regardless of transport. Clients
//!   are told a relay address on their own transport (see [`ServerConfig::public_url`]).
//!   Per-IP limits use the real client IP: `X-Forwarded-For` is honoured only
//!   from `trusted_proxies` (see [`proxy`]).
//! * **ID bindings**: the first key to register an ID owns it; other keys get
//!   `IdConflict` until the binding expires (`binding_ttl` after the owner was
//!   last seen). Persisted under `data_dir` (see [`bindings`]).
//! * **Abuse limits**: per-IP connection rate and concurrency, a global
//!   connection cap, per-IP `Connect` rate, and at most
//!   `max_pending_per_target` / `max_pending_per_pair` brokered-but-unpaired
//!   connects (`ConnectFailed{RateLimited}` beyond that).
//! * **Admin API** (optional, on the WebSocket listener, only with
//!   [`ServerConfig::admin_token`]): `GET /v1/admin/stats` (counts only),
//!   `GET` / `DELETE /v1/admin/ids/{id}` to look up or release an ID binding
//!   (see [`admin`]).
//!
//! ```no_run
//! # async fn demo() -> std::io::Result<()> {
//! let server = kr_server::Server::bind(kr_server::ServerConfig::default()).await?;
//! println!("rendezvous on {}", server.rendezvous_addr());
//! server.run().await; // runs until the future is dropped / the task aborted
//! # Ok(()) }
//! ```
//!
//! Dropping (or aborting the task running) [`Server::run`] stops the listeners
//! and every connection task.

pub mod admin;
pub mod bindings;
pub mod proxy;
mod ratelimit;
mod relay;
mod rendezvous;
mod stats;
pub mod ws;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kr_net::ServerAddr;
use kr_proto::PeerId;
use kr_proto::rendezvous::{RelayAddr, RelayToken};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

pub use admin::{AdminToken, AdminTokenError};
pub use bindings::BindingStore;
pub use proxy::IpCidr;
use ratelimit::lock;
pub use ratelimit::{RateLimit, RateLimiter, ip_key};
use stats::{Stats, bump};

/// Server configuration. [`Default`] matches the CLI defaults, except that
/// `data_dir` is `None` (in-memory bindings) for library/test use; the CLI
/// defaults it to `./kr-data`.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Rendezvous (control) listen address. Default `0.0.0.0:47800`.
    pub rendezvous_addr: SocketAddr,
    /// Relay listen address. Default `0.0.0.0:47801`.
    pub relay_addr: SocketAddr,
    /// Host name/IP advertised to clients for the relay. `None` sends an empty
    /// host, which clients interpret as "same IP as the rendezvous server".
    pub public_relay_host: Option<String>,
    /// Port advertised for the relay (default: the bound relay port).
    pub public_relay_port: Option<u16>,
    /// How long the first relay socket waits for its partner. Default 30 s.
    pub pairing_timeout: Duration,
    /// Close a paired relay connection after this long without traffic. Default 5 min.
    pub relay_idle_timeout: Duration,
    /// Time allowed for `Register` (rendezvous) or `RelayHello` (relay). Default 10 s.
    pub handshake_timeout: Duration,
    /// Drop a registered client after this long without any frame (clients
    /// ping every 15 s). Default 60 s.
    pub client_idle_timeout: Duration,
    /// Max concurrent TCP connections (rendezvous + relay) per client IP. Default 256.
    pub max_conns_per_ip: usize,
    /// New TCP connections per IP. Default burst 60, 5/s.
    pub conn_rate: RateLimit,
    /// `Connect` requests per IP. Default burst 20, 1/s.
    pub connect_rate: RateLimit,
    /// Directory for persistent state (the ID-binding log). `None` keeps
    /// bindings in memory only (lost on restart). Default `None`.
    pub data_dir: Option<PathBuf>,
    /// An ID stays bound to its first key until the owner has been offline
    /// this long. Default 180 days.
    pub binding_ttl: Duration,
    /// Global cap on concurrent TCP connections (rendezvous + relay). Default 10 000.
    pub max_connections: usize,
    /// Max brokered-but-unpaired connects per target ID (0 = unlimited). Default 4.
    pub max_pending_per_target: usize,
    /// Max brokered-but-unpaired connects per (requester, target) (0 = unlimited). Default 2.
    pub max_pending_per_pair: usize,
    /// Byte quota per relayed session, both directions combined (0 = unlimited). Default 0.
    pub relay_max_bytes: u64,
    /// Rate limit per relayed session and direction in bytes/s (0 = unlimited). Default 0.
    pub relay_max_rate: u64,
    /// Absolute maximum duration of a relayed session (`None` = unlimited). Default `None`.
    pub relay_max_session: Option<Duration>,
    /// Optional WebSocket listener (plain HTTP/WebSocket; TLS is the job of a
    /// proxy in front): `/v1/rendezvous`, `/v1/relay`, `/health`. Default `None`.
    pub ws_addr: Option<SocketAddr>,
    /// Peers whose `X-Forwarded-For` header is believed on the WebSocket
    /// listener (the HTTPS proxy). Default empty: the header is ignored.
    pub trusted_proxies: Vec<IpCidr>,
    /// Public WebSocket base URL (`wss://host[:port][/base]`). When set,
    /// clients registered over WebSocket are told the relay is at
    /// `<base>/v1/relay`; when `None` they get an empty WebSocket relay URL,
    /// which means "the base URL you used for the rendezvous". Clients
    /// registered over TCP always get the TCP relay. Default `None`.
    pub public_url: Option<ServerAddr>,
    /// WebSocket ping interval on server-side connections. Default 25 s.
    pub ws_ping_interval: Duration,
    /// Bearer token for the admin API (`/v1/admin/*` on the WebSocket
    /// listener, see [`admin`]). `None` turns the API off: those paths are
    /// `404` like any unknown path. Default `None`.
    pub admin_token: Option<AdminToken>,
    /// How an ID is derived from a key. Always [`kr_net::peer_id_for_key`] in
    /// production (clients verify it); overridable only so tests can simulate
    /// ID collisions.
    #[doc(hidden)]
    pub id_for_key: fn(&[u8; 32]) -> PeerId,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            rendezvous_addr: SocketAddr::from(([0, 0, 0, 0], kr_proto::DEFAULT_RENDEZVOUS_PORT)),
            relay_addr: SocketAddr::from(([0, 0, 0, 0], kr_proto::DEFAULT_RELAY_PORT)),
            public_relay_host: None,
            public_relay_port: None,
            pairing_timeout: Duration::from_secs(30),
            relay_idle_timeout: Duration::from_secs(300),
            handshake_timeout: Duration::from_secs(10),
            client_idle_timeout: Duration::from_secs(60),
            max_conns_per_ip: 256,
            conn_rate: RateLimit {
                burst: 60,
                per_sec: 5.0,
            },
            connect_rate: RateLimit {
                burst: 20,
                per_sec: 1.0,
            },
            data_dir: None,
            binding_ttl: Duration::from_secs(180 * 24 * 60 * 60),
            max_connections: 10_000,
            max_pending_per_target: 4,
            max_pending_per_pair: 2,
            relay_max_bytes: 0,
            relay_max_rate: 0,
            relay_max_session: None,
            ws_addr: None,
            trusted_proxies: Vec::new(),
            public_url: None,
            ws_ping_interval: kr_net::WS_PING_INTERVAL,
            admin_token: None,
            id_for_key: kr_net::peer_id_for_key,
        }
    }
}

/// Bound but not yet running server.
pub struct Server {
    rendezvous: TcpListener,
    relay: TcpListener,
    ws: Option<TcpListener>,
    shared: Arc<Shared>,
}

impl Server {
    /// Bind the listeners (use port 0 for ephemeral ports in tests).
    pub async fn bind(cfg: ServerConfig) -> std::io::Result<Self> {
        if let Some(url) = &cfg.public_url
            && !url.is_websocket()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("public URL must be wss://host[:port][/base] or ws://..., got {url}"),
            ));
        }
        let rendezvous = TcpListener::bind(cfg.rendezvous_addr).await?;
        let relay = TcpListener::bind(cfg.relay_addr).await?;
        let ws = match cfg.ws_addr {
            Some(addr) => Some(TcpListener::bind(addr).await?),
            None => None,
        };
        let relay_public = RelayAddr::tcp(
            cfg.public_relay_host.clone().unwrap_or_default(),
            cfg.public_relay_port.unwrap_or(relay.local_addr()?.port()),
        );
        let ttl = cfg.binding_ttl;
        let bindings = match cfg.data_dir.clone() {
            Some(dir) => tokio::task::spawn_blocking(move || BindingStore::open(&dir, ttl))
                .await
                .map_err(std::io::Error::other)??,
            None => {
                tracing::warn!("no data dir configured: ID bindings are kept in memory only");
                BindingStore::in_memory(ttl)
            }
        };
        let shared = Arc::new(Shared::new(cfg, relay_public, bindings));
        Ok(Self {
            rendezvous,
            relay,
            ws,
            shared,
        })
    }

    /// Actual rendezvous listen address.
    pub fn rendezvous_addr(&self) -> SocketAddr {
        self.rendezvous
            .local_addr()
            .unwrap_or(self.shared.cfg.rendezvous_addr)
    }

    /// Actual relay listen address.
    pub fn relay_addr(&self) -> SocketAddr {
        self.relay
            .local_addr()
            .unwrap_or(self.shared.cfg.relay_addr)
    }

    /// Actual WebSocket listen address, if enabled.
    pub fn ws_addr(&self) -> Option<SocketAddr> {
        let ws = self.ws.as_ref()?;
        ws.local_addr().ok().or(self.shared.cfg.ws_addr)
    }

    /// Accept and serve connections forever. Dropping this future (e.g.
    /// aborting its task) closes the listeners and aborts all connection tasks.
    pub async fn run(self) {
        let Server {
            rendezvous,
            relay,
            ws,
            shared,
        } = self;
        let mut tasks = JoinSet::new();
        let mut sweep = tokio::time::interval(Duration::from_secs(10));
        loop {
            tokio::select! {
                accepted = rendezvous.accept() => match accepted {
                    Ok((stream, addr)) => match shared.admit(addr.ip()) {
                        Some(guard) => {
                            let _ = stream.set_nodelay(true);
                            tasks.spawn(rendezvous::handle(shared.clone(), stream, addr, guard, ClientTransport::Tcp));
                        }
                        None => tracing::debug!(%addr, "rendezvous connection rejected (connection limits)"),
                    },
                    Err(e) => accept_backoff("rendezvous", e).await,
                },
                accepted = relay.accept() => match accepted {
                    Ok((stream, addr)) => match shared.admit(addr.ip()) {
                        Some(guard) => {
                            let _ = stream.set_nodelay(true);
                            tasks.spawn(relay::handle(shared.clone(), Box::new(stream), addr, guard));
                        }
                        None => tracing::debug!(%addr, "relay connection rejected (connection limits)"),
                    },
                    Err(e) => accept_backoff("relay", e).await,
                },
                accepted = accept_optional(ws.as_ref()) => match accepted {
                    Ok((stream, addr)) => match shared.admit_ws(addr.ip()) {
                        Some(admission) => { tasks.spawn(ws::handle(shared.clone(), stream, addr, admission)); }
                        None => tracing::debug!(%addr, "WebSocket connection rejected (connection limits)"),
                    },
                    Err(e) => accept_backoff("websocket", e).await,
                },
                Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                    if let Err(e) = done
                        && e.is_panic()
                    {
                        tracing::error!("connection task panicked");
                    }
                }
                _ = sweep.tick() => shared.sweep(),
            }
        }
    }
}

/// Accept on an optional listener (pending forever without one).
async fn accept_optional(
    listener: Option<&TcpListener>,
) -> std::io::Result<(TcpStream, SocketAddr)> {
    match listener {
        Some(l) => l.accept().await,
        None => std::future::pending().await,
    }
}

/// Transient accept errors (EMFILE, ECONNABORTED...) must not kill the server
/// or spin the CPU.
async fn accept_backoff(which: &'static str, e: std::io::Error) {
    tracing::warn!(listener = which, error = %e, "accept failed");
    tokio::time::sleep(Duration::from_millis(100)).await;
}

/// How a client reached the rendezvous service (decides the relay address it is sent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClientTransport {
    Tcp,
    WebSocket,
}

/// Registry entry for an online peer.
pub(crate) struct PeerEntry {
    pub public_key: [u8; 32],
    pub conn_id: u64,
    pub transport: ClientTransport,
    pub tx: tokio::sync::mpsc::Sender<kr_proto::rendezvous::ServerMsg>,
}

/// Result of a registration attempt.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RegisterOutcome {
    New,
    /// Same key re-registered (e.g. reconnect before the old socket timed
    /// out): the old connection is superseded.
    Replaced,
    /// A different key holds this ID and is online.
    Conflict,
}

/// A server-minted relay token waiting to be used.
pub(crate) struct TokenState {
    pub created: Instant,
    pub initiator_claimed: bool,
    pub responder_claimed: bool,
    pub requester: PeerId,
    pub target: PeerId,
}

/// Pending (brokered, not yet paired) relay tokens with per-target and
/// per-(requester, target) counts.
#[derive(Default)]
pub(crate) struct Tokens {
    map: HashMap<RelayToken, TokenState>,
    by_target: HashMap<PeerId, usize>,
    by_pair: HashMap<(PeerId, PeerId), usize>,
}

impl Tokens {
    pub fn insert(&mut self, token: RelayToken, state: TokenState) {
        *self.by_target.entry(state.target).or_insert(0) += 1;
        *self
            .by_pair
            .entry((state.requester, state.target))
            .or_insert(0) += 1;
        if let Some(old) = self.map.insert(token, state) {
            self.forget(&old);
        }
    }

    pub fn remove(&mut self, token: &RelayToken) -> Option<TokenState> {
        let state = self.map.remove(token)?;
        self.forget(&state);
        Some(state)
    }

    pub fn get_mut(&mut self, token: &RelayToken) -> Option<&mut TokenState> {
        self.map.get_mut(token)
    }

    /// (pending for `target`, pending from `requester` to `target`).
    pub fn pending(&self, requester: PeerId, target: PeerId) -> (usize, usize) {
        (
            self.by_target.get(&target).copied().unwrap_or(0),
            self.by_pair.get(&(requester, target)).copied().unwrap_or(0),
        )
    }

    /// Remove tokens nobody claimed within `unclaimed_ttl`, and any token
    /// older than `max_age`. Returns how many were removed.
    pub fn expire(&mut self, unclaimed_ttl: Duration, max_age: Duration) -> usize {
        let dead: Vec<RelayToken> = self
            .map
            .iter()
            .filter(|(_, t)| token_expired(t, unclaimed_ttl, max_age))
            .map(|(k, _)| *k)
            .collect();
        for k in &dead {
            self.remove(k);
        }
        dead.len()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    fn forget(&mut self, state: &TokenState) {
        decrement(&mut self.by_target, state.target);
        decrement(&mut self.by_pair, (state.requester, state.target));
    }
}

pub(crate) fn token_expired(t: &TokenState, unclaimed_ttl: Duration, max_age: Duration) -> bool {
    let age = t.created.elapsed();
    age > max_age || (!t.initiator_claimed && !t.responder_claimed && age > unclaimed_ttl)
}

fn decrement<K: std::hash::Hash + Eq>(map: &mut HashMap<K, usize>, key: K) {
    if let Some(n) = map.get_mut(&key) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            map.remove(&key);
        }
    }
}

#[derive(Default)]
struct ConnCounts {
    per_ip: HashMap<IpAddr, usize>,
    total: usize,
}

/// A relay-side byte stream: a TCP socket or a WebSocket ([`kr_net::WsStream`]).
pub(crate) trait ByteStream:
    tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin
{
}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin> ByteStream for T {}
pub(crate) type RelayIo = Box<dyn ByteStream>;

/// First relay socket of a pair, waiting for its partner.
pub(crate) struct Waiting {
    pub tx: tokio::sync::oneshot::Sender<(RelayIo, ConnGuard)>,
}

pub(crate) struct Shared {
    pub cfg: ServerConfig,
    /// Relay address sent to clients registered over TCP.
    pub relay_tcp: RelayAddr,
    /// Relay address sent to clients registered over WebSocket.
    pub relay_ws: RelayAddr,
    /// Handshake slots for connections from trusted proxies (see [`ws`]).
    pub ws_handshakes: Arc<Semaphore>,
    pub registry: Mutex<HashMap<PeerId, PeerEntry>>,
    pub bindings: Arc<BindingStore>,
    pub tokens: Mutex<Tokens>,
    pub waiting: Mutex<HashMap<RelayToken, Waiting>>,
    pub conn_limiter: RateLimiter,
    pub connect_limiter: RateLimiter,
    /// Counters for the admin API.
    pub stats: Arc<Stats>,
    conn_counts: Mutex<ConnCounts>,
    next_conn_id: AtomicU64,
    last_cap_warning_ms: AtomicU64,
    last_prune: Mutex<Instant>,
}

impl Shared {
    fn new(cfg: ServerConfig, relay_tcp: RelayAddr, bindings: BindingStore) -> Self {
        let relay_ws = RelayAddr::websocket(
            cfg.public_url
                .as_ref()
                .and_then(ServerAddr::relay_url)
                .unwrap_or_default(),
        );
        Self {
            relay_tcp,
            relay_ws,
            ws_handshakes: Arc::new(Semaphore::new(ws::MAX_PENDING_PROXY_HANDSHAKES)),
            registry: Mutex::new(HashMap::new()),
            bindings: Arc::new(bindings),
            tokens: Mutex::new(Tokens::default()),
            waiting: Mutex::new(HashMap::new()),
            conn_limiter: RateLimiter::new(cfg.conn_rate),
            connect_limiter: RateLimiter::new(cfg.connect_rate),
            stats: Arc::new(Stats::new(bindings::now_ms())),
            conn_counts: Mutex::new(ConnCounts::default()),
            next_conn_id: AtomicU64::new(1),
            last_cap_warning_ms: AtomicU64::new(0),
            last_prune: Mutex::new(Instant::now()),
            cfg,
        }
    }

    /// A token nobody has claimed by now will never pair: both peers dial
    /// right after brokering, and the relay waits `pairing_timeout`.
    pub fn unclaimed_token_ttl(&self) -> Duration {
        self.cfg.handshake_timeout + self.cfg.pairing_timeout
    }

    /// Hard upper bound on a token's life (one side claimed late + pairing wait).
    pub fn token_max_age(&self) -> Duration {
        self.cfg.pairing_timeout * 2 + self.cfg.handshake_timeout
    }

    pub fn next_conn_id(&self) -> u64 {
        self.next_conn_id.fetch_add(1, Ordering::Relaxed)
    }

    /// The relay address for a client on `transport`.
    pub fn relay_for(&self, transport: ClientTransport) -> RelayAddr {
        match transport {
            ClientTransport::Tcp => self.relay_tcp.clone(),
            ClientTransport::WebSocket => self.relay_ws.clone(),
        }
    }

    /// Admission at accept time on the WebSocket listener: untrusted peers
    /// like TCP (by their IP); trusted proxies get a handshake slot and are
    /// admitted by the forwarded client IP once the request head is read.
    fn admit_ws(self: &Arc<Self>, peer: IpAddr) -> Option<ws::Admission> {
        match ws::early_admission_ip(self, peer) {
            Some(ip) => self.admit(ip).map(ws::Admission::Admitted),
            None => {
                let permit = self.ws_handshakes.clone().try_acquire_owned().ok();
                if permit.is_none() {
                    // All proxy handshake slots taken: a global cap.
                    bump(&self.stats.refused_server_full);
                }
                permit.map(ws::Admission::Pending)
            }
        }
    }

    /// Apply the global cap, the per-IP connection rate limit and the
    /// per-IP concurrency cap. `ip` is the real client IP (for WebSocket
    /// connections via a trusted proxy: from `X-Forwarded-For`).
    pub(crate) fn admit(self: &Arc<Self>, ip: IpAddr) -> Option<ConnGuard> {
        if lock(&self.conn_counts).total >= self.cfg.max_connections {
            self.refuse_full();
            return None;
        }
        if !self.conn_limiter.check(ip) {
            bump(&self.stats.refused_rate_limited);
            return None;
        }
        let key = ip_key(ip);
        let mut counts = lock(&self.conn_counts);
        if counts.total >= self.cfg.max_connections {
            drop(counts);
            self.refuse_full();
            return None;
        }
        let n = counts.per_ip.entry(key).or_insert(0);
        if *n >= self.cfg.max_conns_per_ip {
            drop(counts);
            bump(&self.stats.refused_rate_limited);
            return None;
        }
        *n += 1;
        counts.total += 1;
        Some(ConnGuard {
            shared: self.clone(),
            key,
            socket: false,
        })
    }

    /// A connection refused by the global cap.
    fn refuse_full(&self) {
        bump(&self.stats.refused_server_full);
        self.warn_cap();
    }

    /// WARN at most every 10 s while the global connection cap is hit.
    fn warn_cap(&self) {
        let now = bindings::now_ms();
        let last = self.last_cap_warning_ms.load(Ordering::Relaxed);
        if now.saturating_sub(last) >= 10_000
            && self
                .last_cap_warning_ms
                .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            tracing::warn!(
                max_connections = self.cfg.max_connections,
                "global connection cap reached; rejecting connections"
            );
        }
    }

    pub fn register(
        &self,
        id: PeerId,
        public_key: [u8; 32],
        conn_id: u64,
        transport: ClientTransport,
        tx: tokio::sync::mpsc::Sender<kr_proto::rendezvous::ServerMsg>,
    ) -> RegisterOutcome {
        let mut reg = lock(&self.registry);
        let outcome = match reg.get(&id) {
            Some(existing) if existing.public_key != public_key => {
                return RegisterOutcome::Conflict;
            }
            Some(_) => RegisterOutcome::Replaced,
            None => RegisterOutcome::New,
        };
        // Replacing drops the old entry's sender, which ends the old connection task.
        reg.insert(
            id,
            PeerEntry {
                public_key,
                conn_id,
                transport,
                tx,
            },
        );
        outcome
    }

    /// Remove `id` only if it still belongs to `conn_id` (a newer connection
    /// for the same key may have replaced it).
    pub fn unregister(&self, id: PeerId, conn_id: u64) {
        let mut reg = lock(&self.registry);
        if reg.get(&id).is_some_and(|e| e.conn_id == conn_id) {
            reg.remove(&id);
        }
    }

    /// Periodic cleanup: expired tokens, idle rate-limit buckets, and (every
    /// 10 min) expired ID bindings held in memory.
    fn sweep(&self) {
        let expired = lock(&self.tokens).expire(self.unclaimed_token_ttl(), self.token_max_age());
        if expired > 0 {
            tracing::debug!(expired, "expired unpaired relay tokens");
        }
        self.conn_limiter.sweep();
        self.connect_limiter.sweep();
        if self.bindings.needs_maintenance() {
            let store = self.bindings.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(e) = store.maintain(bindings::now_ms()) {
                    tracing::error!(error = %e, "ID binding log compaction failed");
                }
            });
        }
        let mut last_prune = lock(&self.last_prune);
        if last_prune.elapsed() >= Duration::from_secs(600) {
            *last_prune = Instant::now();
            drop(last_prune);
            let pruned = self.bindings.prune(bindings::now_ms());
            if pruned > 0 {
                tracing::info!(pruned, "pruned expired ID bindings");
            }
        }
    }
}

/// Holds one slot of the per-IP concurrent connection cap; released on drop.
pub(crate) struct ConnGuard {
    shared: Arc<Shared>,
    key: IpAddr,
    /// Counted in `stats.sockets` (see [`count_as_socket`](Self::count_as_socket)).
    socket: bool,
}

impl ConnGuard {
    /// Count this connection as an open rendezvous/relay socket for the
    /// admin stats, until the guard is dropped. The guard travels with the
    /// stream (a paired relay socket is handed to its partner's task).
    pub fn count_as_socket(&mut self) {
        if !self.socket {
            self.socket = true;
            bump(&self.shared.stats.sockets);
        }
    }
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        if self.socket {
            self.shared.stats.sockets.fetch_sub(1, Ordering::Relaxed);
        }
        let mut counts = lock(&self.shared.conn_counts);
        counts.total = counts.total.saturating_sub(1);
        decrement(&mut counts.per_ip, self.key);
    }
}

/// Short, non-secret tag for logging a token (first 4 bytes, hex).
pub(crate) fn token_tag(token: &RelayToken) -> String {
    token[..4].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn shared() -> Shared {
        let cfg = ServerConfig::default();
        let store = BindingStore::in_memory(cfg.binding_ttl);
        Shared::new(cfg, RelayAddr::tcp("", 1), store)
    }

    #[test]
    fn registry_conflict_replace_and_unregister() {
        let s = shared();
        let id = PeerId::new(123_456_789).unwrap();
        let (tx1, _rx1) = mpsc::channel(1);
        let (tx2, mut rx2) = mpsc::channel(1);
        let (tx3, _rx3) = mpsc::channel(1);
        let tcp = ClientTransport::Tcp;
        assert_eq!(s.register(id, [1; 32], 1, tcp, tx1), RegisterOutcome::New);
        // A different key claiming the same (online) ID is refused.
        assert_eq!(
            s.register(id, [2; 32], 2, tcp, tx2.clone()),
            RegisterOutcome::Conflict
        );
        // The same key replaces the stale connection (on any transport).
        assert_eq!(
            s.register(id, [1; 32], 3, ClientTransport::WebSocket, tx3),
            RegisterOutcome::Replaced
        );
        // The old connection's cleanup must not remove the new entry.
        s.unregister(id, 1);
        assert!(lock(&s.registry).contains_key(&id));
        s.unregister(id, 3);
        assert!(!lock(&s.registry).contains_key(&id));
        // Once offline, another key may take the ID.
        assert_eq!(s.register(id, [2; 32], 4, tcp, tx2), RegisterOutcome::New);
        drop(s);
        assert!(rx2.try_recv().is_err());
    }

    #[test]
    fn conn_cap_per_ip() {
        let mut cfg = ServerConfig {
            max_conns_per_ip: 2,
            ..ServerConfig::default()
        };
        cfg.conn_rate = RateLimit::UNLIMITED;
        let store = BindingStore::in_memory(cfg.binding_ttl);
        let s = Arc::new(Shared::new(cfg, RelayAddr::tcp("", 1), store));
        let ip: IpAddr = "10.1.1.1".parse().unwrap();
        let a = s.admit(ip).unwrap();
        let _b = s.admit(ip).unwrap();
        assert!(s.admit(ip).is_none());
        assert_eq!(stats::get(&s.stats.refused_rate_limited), 1);
        assert_eq!(stats::get(&s.stats.refused_server_full), 0);
        drop(a);
        assert!(s.admit(ip).is_some());
    }

    #[test]
    fn conn_rate_refusals_are_counted() {
        let cfg = ServerConfig {
            conn_rate: RateLimit {
                burst: 1,
                per_sec: 0.001,
            },
            ..ServerConfig::default()
        };
        let store = BindingStore::in_memory(cfg.binding_ttl);
        let s = Arc::new(Shared::new(cfg, RelayAddr::tcp("", 1), store));
        let ip: IpAddr = "10.2.2.2".parse().unwrap();
        let _a = s.admit(ip).unwrap();
        assert!(s.admit(ip).is_none());
        assert!(s.admit(ip).is_none());
        assert_eq!(stats::get(&s.stats.refused_rate_limited), 2);
    }

    #[test]
    fn socket_gauge_follows_the_guard() {
        let cfg = ServerConfig {
            conn_rate: RateLimit::UNLIMITED,
            ..ServerConfig::default()
        };
        let store = BindingStore::in_memory(cfg.binding_ttl);
        let s = Arc::new(Shared::new(cfg, RelayAddr::tcp("", 1), store));
        let ip: IpAddr = "10.3.3.3".parse().unwrap();
        let plain = s.admit(ip).unwrap(); // e.g. an HTTP request: not a socket
        let mut a = s.admit(ip).unwrap();
        a.count_as_socket();
        a.count_as_socket(); // idempotent
        assert_eq!(stats::get(&s.stats.sockets), 1);
        let moved = a; // handed to a relay partner: still counted
        assert_eq!(stats::get(&s.stats.sockets), 1);
        drop(plain);
        assert_eq!(stats::get(&s.stats.sockets), 1);
        drop(moved);
        assert_eq!(stats::get(&s.stats.sockets), 0);
    }

    #[test]
    fn global_conn_cap() {
        let cfg = ServerConfig {
            max_connections: 3,
            conn_rate: RateLimit::UNLIMITED,
            ..ServerConfig::default()
        };
        let store = BindingStore::in_memory(cfg.binding_ttl);
        let s = Arc::new(Shared::new(cfg, RelayAddr::tcp("", 1), store));
        let guards: Vec<_> = ["10.0.0.1", "10.0.0.2", "10.0.0.3"]
            .iter()
            .map(|ip| s.admit(ip.parse().unwrap()).unwrap())
            .collect();
        assert!(s.admit("10.0.0.4".parse().unwrap()).is_none());
        assert_eq!(stats::get(&s.stats.refused_server_full), 1);
        assert_eq!(stats::get(&s.stats.refused_rate_limited), 0);
        drop(guards);
        assert!(s.admit("10.0.0.4".parse().unwrap()).is_some());
    }

    #[test]
    fn token_counts_and_expiry() {
        let mut t = Tokens::default();
        let (a, b, host) = (
            PeerId::new(111_111_111).unwrap(),
            PeerId::new(222_222_222).unwrap(),
            PeerId::new(333_333_333).unwrap(),
        );
        let state = |requester, created| TokenState {
            created,
            initiator_claimed: false,
            responder_claimed: false,
            requester,
            target: host,
        };
        let now = Instant::now();
        t.insert([1; 16], state(a, now));
        t.insert([2; 16], state(a, now));
        t.insert([3; 16], state(b, now - Duration::from_secs(100)));
        assert_eq!(t.pending(a, host), (3, 2));
        assert_eq!(t.pending(b, host), (3, 1));
        // The old unclaimed token expires; claimed-but-young ones stay.
        if let Some(s) = t.get_mut(&[1; 16]) {
            s.responder_claimed = true;
        }
        assert_eq!(
            t.expire(Duration::from_secs(40), Duration::from_secs(70)),
            1
        );
        assert_eq!(t.pending(b, host), (2, 0));
        t.remove(&[1; 16]);
        t.remove(&[2; 16]);
        assert_eq!(t.pending(a, host), (0, 0));
        assert_eq!(t.len(), 0);
        assert!(t.by_target.is_empty() && t.by_pair.is_empty());
    }
}
