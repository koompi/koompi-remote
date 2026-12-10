//! Service-wide password brute-force protection (host side).
//!
//! Wrong passwords are counted per viewer identity key across sessions, so
//! reconnecting does not reset the count. Every [`MAX_PASSWORD_ATTEMPTS`]
//! failures lock that key for the next entry of `Tuning::auth_lockouts`
//! (escalating, last one repeats). Independently, more than
//! `auth_global_max_failures` failures from any keys within
//! `auth_global_window` pause password authentication for everyone for
//! `auth_global_pause`. While locked, passwords are refused before argon2
//! runs. A correct password forgets the key.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::{MAX_PASSWORD_ATTEMPTS, Tuning};

/// Keys remembered at most (identities are free to create; the global pause
/// covers floods from many keys).
const MAX_TRACKED_KEYS: usize = 4096;
/// An unlocked key with no failure for this long is forgotten.
const FORGET_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

struct KeyState {
    /// Failures since the last lock (or since the key was first seen).
    since_lock: u32,
    /// Failures since the last success.
    total: u32,
    /// Locks so far (selects the next lock duration).
    locks: u32,
    locked_until: Option<Instant>,
    last_failure: Instant,
}

impl KeyState {
    fn locked(&self, now: Instant) -> bool {
        self.locked_until.is_some_and(|t| t > now)
    }
}

/// Result of recording a wrong password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Failure {
    /// Failures from this key since its last success.
    pub failures: u32,
    /// Password auth for this key is refused until then (key lock or global
    /// pause, whichever ends later).
    pub locked_until: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct AuthThrottle {
    keys: HashMap<[u8; 32], KeyState>,
    /// Failure times within the global window, oldest first.
    recent: VecDeque<Instant>,
    paused_until: Option<Instant>,
}

impl AuthThrottle {
    /// When password auth stops being refused for `key`, if it is now.
    pub fn locked_until(&self, key: &[u8; 32], now: Instant) -> Option<Instant> {
        let key_lock = self.keys.get(key).and_then(|k| k.locked_until).filter(|t| *t > now);
        let global = self.paused_until.filter(|t| *t > now);
        key_lock.max(global)
    }

    /// Record a wrong password from `key`.
    pub fn failure(&mut self, key: [u8; 32], now: Instant, t: &Tuning) -> Failure {
        self.prune(now);
        if !self.keys.contains_key(&key) && self.keys.len() >= MAX_TRACKED_KEYS {
            self.evict_one(now);
        }
        let k = self.keys.entry(key).or_insert(KeyState {
            since_lock: 0,
            total: 0,
            locks: 0,
            locked_until: None,
            last_failure: now,
        });
        k.since_lock += 1;
        k.total = k.total.saturating_add(1);
        k.last_failure = now;
        if k.since_lock >= MAX_PASSWORD_ATTEMPTS {
            k.since_lock = 0;
            k.locks = k.locks.saturating_add(1);
            k.locked_until = Some(now + lockout(&t.auth_lockouts, k.locks));
        }
        let failures = k.total;

        self.recent.push_back(now);
        while self.recent.front().is_some_and(|f| now.duration_since(*f) > t.auth_global_window) {
            self.recent.pop_front();
        }
        if self.recent.len() > t.auth_global_max_failures as usize {
            self.paused_until = Some(now + t.auth_global_pause);
        }
        Failure { failures, locked_until: self.locked_until(&key, now) }
    }

    /// A correct password from `key`: forget its failures and locks.
    pub fn success(&mut self, key: &[u8; 32]) {
        self.keys.remove(key);
    }

    fn prune(&mut self, now: Instant) {
        self.keys.retain(|_, k| k.locked(now) || now.duration_since(k.last_failure) < FORGET_AFTER);
    }

    /// Drop the unlocked key with the oldest failure (or, if all are locked,
    /// the one whose lock ends first).
    fn evict_one(&mut self, now: Instant) {
        let victim = self
            .keys
            .iter()
            .min_by_key(|(_, k)| (k.locked(now), k.locked_until, k.last_failure))
            .map(|(key, _)| *key);
        if let Some(key) = victim {
            self.keys.remove(&key);
        }
    }
}

/// Duration of the `n`-th lock (1-based); the last configured one repeats.
fn lockout(lockouts: &[Duration], n: u32) -> Duration {
    let i = (n.max(1) - 1) as usize;
    lockouts.get(i).or(lockouts.last()).copied().unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuning() -> Tuning {
        Tuning {
            auth_lockouts: vec![Duration::from_secs(60), Duration::from_secs(300), Duration::from_secs(3600)],
            auth_global_window: Duration::from_secs(600),
            auth_global_max_failures: 10,
            auth_global_pause: Duration::from_secs(300),
            ..Tuning::default()
        }
    }

    const A: [u8; 32] = [1; 32];
    const B: [u8; 32] = [2; 32];

    #[test]
    fn locks_after_three_and_escalates() {
        let t = tuning();
        let mut th = AuthThrottle::default();
        let t0 = Instant::now();
        assert_eq!(th.failure(A, t0, &t), Failure { failures: 1, locked_until: None });
        assert_eq!(th.failure(A, t0, &t).locked_until, None);
        let f = th.failure(A, t0, &t);
        assert_eq!(f, Failure { failures: 3, locked_until: Some(t0 + Duration::from_secs(60)) });
        assert_eq!(th.locked_until(&A, t0 + Duration::from_secs(59)), Some(t0 + Duration::from_secs(60)));
        assert_eq!(th.locked_until(&B, t0), None, "other keys are not affected");

        // Lock over: three more tries, then a longer lock; then the cap repeats.
        let t1 = t0 + Duration::from_secs(61);
        assert_eq!(th.locked_until(&A, t1), None);
        th.failure(A, t1, &t);
        th.failure(A, t1, &t);
        assert_eq!(th.failure(A, t1, &t).locked_until, Some(t1 + Duration::from_secs(300)));
        let t2 = t1 + Duration::from_secs(301);
        for _ in 0..2 {
            th.failure(A, t2, &t);
        }
        assert_eq!(th.failure(A, t2, &t).locked_until, Some(t2 + Duration::from_secs(3600)));
        let t3 = t2 + Duration::from_secs(3601);
        for _ in 0..2 {
            th.failure(A, t3, &t);
        }
        let f = th.failure(A, t3, &t);
        assert_eq!(f, Failure { failures: 12, locked_until: Some(t3 + Duration::from_secs(3600)) });

        th.success(&A);
        assert_eq!(th.locked_until(&A, t3), None);
        assert_eq!(th.failure(A, t3, &t).failures, 1);
    }

    #[test]
    fn global_pause_after_a_burst_from_many_keys() {
        let t = tuning();
        let mut th = AuthThrottle::default();
        let t0 = Instant::now();
        for i in 0..10u8 {
            let f = th.failure([i + 10; 32], t0, &t);
            assert_eq!(f.locked_until, None, "failure {i}");
        }
        let f = th.failure([99; 32], t0, &t);
        assert_eq!(f.locked_until, Some(t0 + Duration::from_secs(300)));
        assert_eq!(th.locked_until(&B, t0), Some(t0 + Duration::from_secs(300)), "everyone is paused");
        assert_eq!(th.locked_until(&B, t0 + Duration::from_secs(301)), None);
    }

    #[test]
    fn old_failures_leave_the_global_window() {
        let t = tuning();
        let mut th = AuthThrottle::default();
        let t0 = Instant::now();
        for i in 0..10u8 {
            th.failure([i + 10; 32], t0, &t);
        }
        let later = t0 + Duration::from_secs(601);
        assert_eq!(th.failure([99; 32], later, &t).locked_until, None);
    }

    #[test]
    fn memory_is_bounded() {
        let t = Tuning { auth_global_max_failures: u32::MAX, ..tuning() };
        let mut th = AuthThrottle::default();
        let t0 = Instant::now();
        for i in 0..(MAX_TRACKED_KEYS as u32 + 100) {
            let mut key = [0u8; 32];
            key[..4].copy_from_slice(&i.to_le_bytes());
            th.failure(key, t0, &t);
        }
        assert_eq!(th.keys.len(), MAX_TRACKED_KEYS);
        // Forgotten after a quiet day.
        th.failure(A, t0 + FORGET_AFTER + Duration::from_secs(1), &t);
        assert_eq!(th.keys.len(), 1);
    }

    #[test]
    fn lockout_index() {
        let l = [Duration::from_secs(1), Duration::from_secs(2)];
        assert_eq!(lockout(&l, 1), Duration::from_secs(1));
        assert_eq!(lockout(&l, 2), Duration::from_secs(2));
        assert_eq!(lockout(&l, 9), Duration::from_secs(2));
        assert_eq!(lockout(&[], 1), Duration::ZERO);
    }
}
