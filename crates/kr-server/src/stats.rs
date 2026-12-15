//! Server counters for the admin API (`GET /v1/admin/stats`, see [`crate::admin`]).
//!
//! Plain relaxed atomics: they are read once in a while by the admin and
//! bumped on connection events and per relay read (never under a lock). Totals
//! count since this process started and reset on restart. Counts only: no IDs,
//! keys or addresses are kept here.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub(crate) struct Stats {
    /// When this server started (Unix ms).
    pub started_at_ms: u64,
    /// Open rendezvous + relay connections (TCP, and WebSocket after the upgrade).
    pub sockets: AtomicU64,
    /// Paired relay sessions currently piping.
    pub relays_active: AtomicU64,
    /// Relay sessions that got paired.
    pub relays_total: AtomicU64,
    /// Bytes piped through the relay, both directions (counted as they are read).
    pub relay_bytes_total: AtomicU64,
    /// `Connect` requests brokered (`ConnectReady` sent).
    pub connects_total: AtomicU64,
    /// Connections or `Connect`s refused by per-IP rate/concurrency or pending-connect limits.
    pub refused_rate_limited: AtomicU64,
    /// Registrations refused with `IdConflict`.
    pub refused_id_conflict: AtomicU64,
    /// Connections refused by a global cap.
    pub refused_server_full: AtomicU64,
    /// `Connect`s to an ID that is not online.
    pub refused_target_offline: AtomicU64,
}

impl Stats {
    pub fn new(started_at_ms: u64) -> Self {
        Self {
            started_at_ms,
            ..Self::default()
        }
    }
}

/// Add one to a counter.
pub(crate) fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

/// Add `n` to a counter.
pub(crate) fn add(counter: &AtomicU64, n: u64) {
    counter.fetch_add(n, Ordering::Relaxed);
}

/// Read a counter.
pub(crate) fn get(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::Relaxed)
}

/// Counts one in a gauge while alive.
pub(crate) struct Active<'a>(&'a AtomicU64);

impl<'a> Active<'a> {
    pub fn new(gauge: &'a AtomicU64) -> Self {
        bump(gauge);
        Self(gauge)
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
