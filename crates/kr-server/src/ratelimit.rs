//! Per-IP token-bucket rate limiting and concurrent-connection caps.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Token bucket parameters: `burst` requests at once, refilled at `per_sec`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateLimit {
    pub burst: u32,
    pub per_sec: f64,
}

impl RateLimit {
    /// Effectively unlimited (for tests / trusted deployments).
    pub const UNLIMITED: Self = Self {
        burst: u32::MAX,
        per_sec: f64::MAX,
    };
}

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token bucket per client IP (IPv6 grouped by /64, IPv4-mapped v6 as v4).
#[derive(Debug)]
pub struct RateLimiter {
    limit: RateLimit,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl RateLimiter {
    pub fn new(limit: RateLimit) -> Self {
        Self {
            limit,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Take one token for `ip`; `false` means "rate limited".
    pub fn check(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let burst = f64::from(self.limit.burst);
        let mut buckets = lock(&self.buckets);
        let b = buckets.entry(ip_key(ip)).or_insert(Bucket {
            tokens: burst,
            last: now,
        });
        let refill = now.duration_since(b.last).as_secs_f64() * self.limit.per_sec;
        b.tokens = (b.tokens + refill).min(burst);
        b.last = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// Forget buckets that have refilled completely (keeps the map small).
    pub fn sweep(&self) {
        let now = Instant::now();
        let burst = f64::from(self.limit.burst);
        let per_sec = self.limit.per_sec;
        lock(&self.buckets)
            .retain(|_, b| b.tokens + now.duration_since(b.last).as_secs_f64() * per_sec < burst);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        lock(&self.buckets).len()
    }
}

/// Group addresses so one client cannot trivially rotate around the limit:
/// IPv6 by /64 prefix, IPv4-mapped IPv6 as plain IPv4.
pub fn ip_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let mut seg = v6.segments();
            seg[4..].fill(0);
            IpAddr::V6(seg.into())
        }
    }
}

/// Lock ignoring poisoning: the maps stay consistent because no code panics
/// while holding these locks, and a server must never die from it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn bucket_limits_and_refills() {
        let rl = RateLimiter::new(RateLimit {
            burst: 3,
            per_sec: 1000.0,
        });
        let ip = IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4));
        assert!(rl.check(ip) && rl.check(ip) && rl.check(ip));
        assert!(!rl.check(ip));
        // another IP is independent
        assert!(rl.check(IpAddr::V4(Ipv4Addr::new(5, 6, 7, 8))));
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(rl.check(ip));
    }

    #[test]
    fn sweep_drops_full_buckets() {
        let rl = RateLimiter::new(RateLimit {
            burst: 2,
            per_sec: 1000.0,
        });
        rl.check(IpAddr::V4(Ipv4Addr::LOCALHOST));
        std::thread::sleep(std::time::Duration::from_millis(5));
        rl.sweep();
        assert_eq!(rl.len(), 0);
    }

    #[test]
    fn ipv6_grouped_by_prefix() {
        let a: Ipv6Addr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: Ipv6Addr = "2001:db8:1:2:bbbb::2".parse().unwrap();
        assert_eq!(ip_key(a.into()), ip_key(b.into()));
        let mapped: Ipv6Addr = "::ffff:10.0.0.1".parse().unwrap();
        assert_eq!(
            ip_key(mapped.into()),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
        );
    }
}
