//! Relay: pair two sockets by server-minted token, then pipe bytes blindly.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use kr_net::framing::{RELAY_HELLO_MAX_LEN, read_frame};
use kr_proto::PROTOCOL_VERSION;
use kr_proto::rendezvous::{RelayHello, RelayRole, RelayToken};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;
use tracing::Instrument;

use crate::ratelimit::lock;
use crate::stats::{Active, Stats, add, bump};
use crate::{ConnGuard, RelayIo, Shared, Waiting, token_expired, token_tag};

const COPY_BUF: usize = 64 * 1024;
/// Bytes that must flow before the idle timer is refreshed, so a trickle of a
/// few bytes cannot keep a relay pair alive. A live session's own keepalive
/// (Ping/Pong every 5 s, ~35 B each way) crosses this in well under a minute.
const IDLE_MIN_BYTES: u64 = 512;

/// Per-pair limits from the server config.
#[derive(Debug, Clone, Copy)]
struct PipeLimits {
    idle_timeout: Duration,
    max_bytes: u64,
    max_rate: u64,
    max_session: Option<Duration>,
}

/// Serve one relay connection: a TCP socket or an upgraded WebSocket. The
/// two sockets of a pair may use different transports; bytes are spliced
/// unchanged.
pub(crate) async fn handle(
    shared: Arc<Shared>,
    stream: RelayIo,
    addr: SocketAddr,
    mut guard: ConnGuard,
) {
    guard.count_as_socket();
    let span = tracing::info_span!("relay", %addr, token = tracing::field::Empty, role = tracing::field::Empty);
    serve(shared, stream, guard).instrument(span).await
}

async fn serve(shared: Arc<Shared>, mut stream: RelayIo, guard: ConnGuard) {
    // Read exactly the hello frame (no buffering: the next bytes belong to the peer).
    let mut buf = Vec::new();
    match tokio::time::timeout(
        shared.cfg.handshake_timeout,
        read_frame(&mut stream, RELAY_HELLO_MAX_LEN, &mut buf),
    )
    .await
    {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => return,
        Ok(Err(e)) => {
            tracing::debug!(error = %e, "bad relay hello frame");
            return;
        }
        Err(_) => {
            tracing::debug!("no relay hello before timeout");
            return;
        }
    }
    let hello: RelayHello = match kr_proto::decode(&buf) {
        Ok(h) => h,
        Err(_) => {
            tracing::debug!("malformed relay hello");
            return;
        }
    };
    let span = tracing::Span::current();
    span.record("token", tracing::field::display(token_tag(&hello.token)));
    span.record("role", tracing::field::debug(hello.role));
    if hello.version != PROTOCOL_VERSION {
        tracing::info!(
            client_version = hello.version,
            "relay hello with unsupported version"
        );
        return;
    }
    if !claim(&shared, &hello.token, hello.role) {
        tracing::info!("unknown/expired token or role already taken");
        return;
    }

    // Either hand our socket to the waiting partner, or wait for one.
    let partner_tx = {
        let mut waiting = lock(&shared.waiting);
        match waiting.remove(&hello.token) {
            Some(w) => Ok(w.tx),
            None => {
                let (tx, rx) = oneshot::channel();
                waiting.insert(hello.token, Waiting { tx });
                Err(rx)
            }
        }
    };
    match partner_tx {
        Ok(tx) => {
            if tx.send((stream, guard)).is_err() {
                tracing::debug!("partner gave up just before pairing");
            }
        }
        Err(rx) => match tokio::time::timeout(shared.cfg.pairing_timeout, rx).await {
            Ok(Ok((partner, partner_guard))) => {
                lock(&shared.tokens).remove(&hello.token);
                bump(&shared.stats.relays_total);
                let _active = Active::new(&shared.stats.relays_active);
                tracing::info!("relay paired");
                let limits = PipeLimits {
                    idle_timeout: shared.cfg.relay_idle_timeout,
                    max_bytes: shared.cfg.relay_max_bytes,
                    max_rate: shared.cfg.relay_max_rate,
                    max_session: shared.cfg.relay_max_session,
                };
                pipe(stream, partner, limits, shared.stats.clone()).await;
                drop(partner_guard);
            }
            Ok(Err(_)) | Err(_) => {
                lock(&shared.waiting).remove(&hello.token);
                lock(&shared.tokens).remove(&hello.token);
                tracing::info!("relay pairing timed out");
            }
        },
    }
}

/// Mark `role` of `token` as used. Only server-minted, unexpired tokens are
/// accepted, and each role only once — the relay is not an open proxy.
fn claim(shared: &Shared, token: &RelayToken, role: RelayRole) -> bool {
    let (unclaimed_ttl, max_age) = (shared.unclaimed_token_ttl(), shared.token_max_age());
    let mut tokens = lock(&shared.tokens);
    let Some(t) = tokens.get_mut(token) else {
        return false;
    };
    if token_expired(t, unclaimed_ttl, max_age) {
        tokens.remove(token);
        return false;
    }
    let Some(t) = tokens.get_mut(token) else {
        return false;
    };
    let slot = match role {
        RelayRole::Initiator => &mut t.initiator_claimed,
        RelayRole::Responder => &mut t.responder_claimed,
    };
    if *slot {
        return false;
    }
    *slot = true;
    true
}

async fn pipe(a: RelayIo, b: RelayIo, limits: PipeLimits, stats: Arc<Stats>) {
    let activity = Arc::new(Activity::new());
    let quota = Arc::new(Quota {
        max: limits.max_bytes,
        used: AtomicU64::new(0),
    });
    let mut a = Tracked::new(
        a,
        activity.clone(),
        quota.clone(),
        stats.clone(),
        limits.max_rate,
    );
    let mut b = Tracked::new(b, activity.clone(), quota.clone(), stats, limits.max_rate);
    let idle_timeout = limits.idle_timeout;
    let check_every = (idle_timeout / 4).clamp(Duration::from_millis(10), Duration::from_secs(5));
    let mut check = tokio::time::interval(check_every);
    let max_session = async move {
        match limits.max_session {
            Some(d) => tokio::time::sleep(d).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(max_session);
    let copy = tokio::io::copy_bidirectional_with_sizes(&mut a, &mut b, COPY_BUF, COPY_BUF);
    tokio::pin!(copy);
    loop {
        tokio::select! {
            result = &mut copy => {
                match result {
                    Ok((a_to_b, b_to_a)) => tracing::info!(a_to_b, b_to_a, "relay closed"),
                    Err(_) if quota.exceeded() => tracing::info!(max_bytes = quota.max, "relay byte quota exceeded; closed"),
                    Err(e) => tracing::info!(error = %e, "relay closed with error"),
                }
                return;
            }
            _ = check.tick() => {
                if activity.idle_for() >= idle_timeout {
                    tracing::info!("relay idle timeout");
                    return;
                }
            }
            _ = &mut max_session => {
                tracing::info!("relay maximum session duration reached");
                return;
            }
        }
    }
}

/// Last time meaningful traffic (≥ `IDLE_MIN_BYTES` since the previous
/// refresh) flowed in either direction of a relayed pair.
struct Activity {
    base: Instant,
    last_ms: AtomicU64,
    pending: AtomicU64,
}

impl Activity {
    fn new() -> Self {
        Self {
            base: Instant::now(),
            last_ms: AtomicU64::new(0),
            pending: AtomicU64::new(0),
        }
    }

    fn record(&self, n: u64) {
        if self.pending.fetch_add(n, Ordering::Relaxed) + n >= IDLE_MIN_BYTES {
            self.pending.store(0, Ordering::Relaxed);
            let ms = u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.last_ms.store(ms, Ordering::Relaxed);
        }
    }

    fn idle_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_ms.load(Ordering::Relaxed));
        self.base.elapsed().saturating_sub(last)
    }
}

/// Byte quota shared by both directions of a pair (`max == 0` = unlimited).
struct Quota {
    max: u64,
    used: AtomicU64,
}

impl Quota {
    fn exceeded(&self) -> bool {
        self.max != 0 && self.used.load(Ordering::Relaxed) >= self.max
    }
}

/// Token bucket for one direction (bytes read from one socket).
struct Throttle {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: tokio::time::Instant,
    sleep: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl Throttle {
    fn new(bytes_per_sec: u64) -> Self {
        let rate = bytes_per_sec as f64;
        let burst = rate.max(COPY_BUF as f64);
        Self {
            rate,
            burst,
            tokens: burst,
            last: tokio::time::Instant::now(),
            sleep: None,
        }
    }

    /// Ready once the bucket is positive (reads may overdraw it by one buffer;
    /// the debt delays the next read, so the average rate holds).
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        loop {
            let now = tokio::time::Instant::now();
            self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate)
                .min(self.burst);
            self.last = now;
            if self.tokens > 0.0 {
                self.sleep = None;
                return Poll::Ready(());
            }
            let deadline = now + Duration::from_secs_f64((1.0 - self.tokens) / self.rate);
            let sleep = self
                .sleep
                .get_or_insert_with(|| Box::pin(tokio::time::sleep_until(deadline)));
            sleep.as_mut().reset(deadline);
            ready!(sleep.as_mut().poll(cx));
        }
    }
}

/// Stream wrapper that records activity, enforces quota and rate, and adds
/// the bytes it reads to the server-wide relay byte count.
struct Tracked<S> {
    inner: S,
    activity: Arc<Activity>,
    quota: Arc<Quota>,
    stats: Arc<Stats>,
    throttle: Option<Throttle>,
}

impl<S> Tracked<S> {
    fn new(
        inner: S,
        activity: Arc<Activity>,
        quota: Arc<Quota>,
        stats: Arc<Stats>,
        max_rate: u64,
    ) -> Self {
        let throttle = (max_rate > 0).then(|| Throttle::new(max_rate));
        Self {
            inner,
            activity,
            quota,
            stats,
            throttle,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Tracked<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.quota.exceeded() {
            return Poll::Ready(Err(io::Error::other("relay byte quota exceeded")));
        }
        if let Some(t) = this.throttle.as_mut() {
            ready!(t.poll_ready(cx));
        }
        let before = buf.filled().len();
        let res = Pin::new(&mut this.inner).poll_read(cx, buf);
        if matches!(res, Poll::Ready(Ok(()))) {
            let n = (buf.filled().len() - before) as u64;
            if n > 0 {
                this.activity.record(n);
                this.quota.used.fetch_add(n, Ordering::Relaxed);
                add(&this.stats.relay_bytes_total, n);
                if let Some(t) = this.throttle.as_mut() {
                    t.tokens -= n as f64;
                }
            }
        }
        res
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Tracked<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
