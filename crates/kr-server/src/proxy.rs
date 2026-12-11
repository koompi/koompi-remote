//! Trusted reverse proxies: CIDR ranges and the real client IP from
//! `X-Forwarded-For`.
//!
//! Behind an HTTPS proxy every WebSocket connection arrives from the proxy's
//! address. The per-IP limits must apply to the real client, which the proxy
//! appends to `X-Forwarded-For`. That header is client-controlled, so it is
//! only believed when the TCP peer is inside a configured trusted range, and
//! then read from the right: the first address that is *not* itself a
//! trusted proxy is the client. Anything a client put in the header further
//! left (a spoofed address) is never reached.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

/// An IP network such as `172.30.0.0/16` or `fd00::/8`. A bare address is a
/// single host (`/32` or `/128`). Host bits are masked off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IpCidr {
    addr: IpAddr,
    prefix: u8,
}

impl IpCidr {
    /// `addr/prefix`; `None` if the prefix is too long for the family.
    pub fn new(addr: IpAddr, prefix: u8) -> Option<Self> {
        let addr = canonical_ip(addr);
        let max = if addr.is_ipv4() { 32 } else { 128 };
        (prefix <= max).then(|| Self {
            addr: mask(addr, prefix),
            prefix,
        })
    }

    /// Whether `ip` (IPv4-mapped IPv6 counts as IPv4) is inside this network.
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical_ip(ip);
        ip.is_ipv4() == self.addr.is_ipv4() && mask(ip, self.prefix) == self.addr
    }
}

impl FromStr for IpCidr {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let bad = || format!("invalid CIDR {s:?} (expected e.g. 172.30.0.0/16 or 10.0.0.1)");
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => {
                let prefix: u8 = p.parse().map_err(|_| bad())?;
                (a, Some(prefix))
            }
            None => (s, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| bad())?;
        let addr = canonical_ip(addr);
        let prefix = prefix.unwrap_or(if addr.is_ipv4() { 32 } else { 128 });
        IpCidr::new(addr, prefix).ok_or_else(bad)
    }
}

impl fmt::Display for IpCidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.prefix)
    }
}

/// IPv4-mapped IPv6 (`::ffff:a.b.c.d`) as plain IPv4, so dual-stack sockets
/// match IPv4 ranges.
pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

fn mask(ip: IpAddr, prefix: u8) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => {
            let bits = u32::from(v4);
            let m = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V4((bits & m).into())
        }
        IpAddr::V6(v6) => {
            let bits = u128::from(v6);
            let m = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V6((bits & m).into())
        }
    }
}

/// Whether `ip` is inside any of `trusted`.
pub fn is_trusted(ip: IpAddr, trusted: &[IpCidr]) -> bool {
    trusted.iter().any(|c| c.contains(ip))
}

/// Max `X-Forwarded-For` hops looked at (the header is bounded by the
/// request head size anyway).
const MAX_HOPS: usize = 32;

/// The client IP for a connection from `peer` carrying the given
/// `X-Forwarded-For` header values (in order of appearance).
///
/// * `peer` not trusted: `peer` (the header is ignored entirely).
/// * otherwise walk the hops right to left, skipping trusted proxies; the
///   first untrusted hop is the client. If every hop is trusted, the
///   leftmost one; if a hop does not parse, the last good hop before it
///   (or `peer`).
pub fn client_ip(peer: IpAddr, forwarded_for: &[&str], trusted: &[IpCidr]) -> IpAddr {
    let peer = canonical_ip(peer);
    if !is_trusted(peer, trusted) {
        return peer;
    }
    let hops: Vec<&str> = forwarded_for.iter().flat_map(|v| v.split(',')).collect();
    let mut client = peer;
    for hop in hops.iter().rev().take(MAX_HOPS) {
        let Some(ip) = parse_hop(hop) else {
            break;
        };
        client = ip;
        if !is_trusted(ip, trusted) {
            break;
        }
    }
    client
}

/// One `X-Forwarded-For` entry: `1.2.3.4`, `1.2.3.4:5678`, `2001:db8::1`,
/// `[2001:db8::1]` or `[2001:db8::1]:443`.
fn parse_hop(hop: &str) -> Option<IpAddr> {
    let hop = hop.trim().trim_matches('"');
    if let Ok(ip) = hop.parse::<IpAddr>() {
        return Some(canonical_ip(ip));
    }
    if let Ok(sa) = hop.parse::<std::net::SocketAddr>() {
        return Some(canonical_ip(sa.ip()));
    }
    let inner = hop.strip_prefix('[')?.split(']').next()?;
    inner.parse::<IpAddr>().ok().map(canonical_ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cidrs(list: &[&str]) -> Vec<IpCidr> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn cidr_parsing_and_matching() {
        let c: IpCidr = "172.30.0.1/16".parse().unwrap();
        assert_eq!(c.to_string(), "172.30.0.0/16");
        assert!(c.contains(ip("172.30.0.1")));
        assert!(c.contains(ip("172.30.255.9")));
        assert!(c.contains(ip("::ffff:172.30.0.1")));
        assert!(!c.contains(ip("172.31.0.1")));
        assert!(!c.contains(ip("2001:db8::1")));

        let host: IpCidr = " 10.0.0.1 ".parse().unwrap();
        assert_eq!(host.to_string(), "10.0.0.1/32");
        assert!(host.contains(ip("10.0.0.1")) && !host.contains(ip("10.0.0.2")));

        let v6: IpCidr = "fd00::/8".parse().unwrap();
        assert!(v6.contains(ip("fd12:3456::1")) && !v6.contains(ip("fe80::1")));
        let all: IpCidr = "0.0.0.0/0".parse().unwrap();
        assert!(all.contains(ip("8.8.8.8")) && !all.contains(ip("::1")));
        let mapped: IpCidr = "::ffff:10.1.2.3".parse().unwrap();
        assert_eq!(mapped.to_string(), "10.1.2.3/32");

        for bad in [
            "",
            "10.0.0.0/33",
            "::/129",
            "10.0.0/8",
            "x/8",
            "10.0.0.0/-1",
            "10.0.0.0/",
        ] {
            assert!(bad.parse::<IpCidr>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn forwarded_for_only_from_trusted_proxies() {
        let trusted = cidrs(&["172.30.0.0/16"]);
        let proxy = ip("172.30.0.1");
        // Trusted proxy: the appended client address is used.
        assert_eq!(
            client_ip(proxy, &["203.0.113.9"], &trusted),
            ip("203.0.113.9")
        );
        // A spoofed entry from the client is to the left and never reached.
        assert_eq!(
            client_ip(proxy, &["6.6.6.6, 203.0.113.9"], &trusted),
            ip("203.0.113.9")
        );
        // Several headers count as one list, in order.
        assert_eq!(
            client_ip(proxy, &["6.6.6.6", "203.0.113.9"], &trusted),
            ip("203.0.113.9")
        );
        // Chained trusted proxies are skipped.
        assert_eq!(
            client_ip(proxy, &["203.0.113.9, 172.30.5.5"], &trusted),
            ip("203.0.113.9")
        );
        // Ports and brackets.
        assert_eq!(
            client_ip(proxy, &["[2001:db8::7]:4444"], &trusted),
            ip("2001:db8::7")
        );
        assert_eq!(
            client_ip(proxy, &["203.0.113.9:5555"], &trusted),
            ip("203.0.113.9")
        );
        assert_eq!(
            client_ip(proxy, &["::ffff:203.0.113.9"], &trusted),
            ip("203.0.113.9")
        );
        // No header, or garbage: the proxy itself (never a made-up address).
        assert_eq!(client_ip(proxy, &[], &trusted), proxy);
        assert_eq!(client_ip(proxy, &["unknown"], &trusted), proxy);
        assert_eq!(
            client_ip(proxy, &["6.6.6.6, garbage, 172.30.9.9"], &trusted),
            ip("172.30.9.9")
        );

        // Untrusted peer: the header is ignored, whatever it says.
        let direct = ip("198.51.100.4");
        assert_eq!(client_ip(direct, &["203.0.113.9"], &trusted), direct);
        assert_eq!(client_ip(proxy, &["203.0.113.9"], &[]), proxy);
        // IPv4-mapped peers match IPv4 ranges.
        assert_eq!(
            client_ip(ip("::ffff:172.30.0.1"), &["203.0.113.9"], &trusted),
            ip("203.0.113.9")
        );
    }
}
