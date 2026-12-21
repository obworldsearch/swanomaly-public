//! The client address behind a reverse proxy (review finding A-1).
//!
//! Behind Caddy every connection reaches a service from the loopback (or the host's own) address, so a limiter keyed on the
//! socket peer puts every visitor into ONE bucket. This module takes the client address from `X-Forwarded-For`, which
//! Caddy sets, but ONLY when the socket peer is a configured trusted proxy. A peer that is not in the list is never believed:
//! its header is ignored and its own address is the key, exactly as before the list existed. The default list is empty.
//!
//! Rules, all pinned by the tests below:
//! - the header is read from its RIGHT end (the proxies append, so the right end is what the nearest proxy saw); entries that
//!   are themselves trusted proxies are skipped; the first other address is the client;
//! - an entry that is not an address (garbage, a name, `unknown`) ends the walk and the last address we can vouch for is the
//!   key, so a forged left part can never move the key;
//! - at most [`MAX_HOPS`] entries are read, so a header of thousands of commas costs nothing;
//! - addresses may carry a port or brackets (`1.2.3.4:5`, `[::1]:5`) and IPv4-mapped IPv6 is the IPv4 address, so one client
//!   has one key.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use axum::http::HeaderMap;

/// The header a proxy appends the client address to (Caddy's `reverse_proxy` sets it).
pub const FORWARDED_FOR: &str = "x-forwarded-for";

/// Most header entries read from the right. A real chain has one or two.
pub const MAX_HOPS: usize = 8;

/// One trusted proxy: an address or a network (`10.0.0.0/8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Net {
    base: IpAddr,
    prefix: u8,
}

impl Net {
    fn contains(&self, ip: IpAddr) -> bool {
        match (self.base, ip) {
            (IpAddr::V4(b), IpAddr::V4(a)) => {
                let mask = if self.prefix == 0 { 0 } else { u32::MAX << (32 - u32::from(self.prefix)) };
                u32::from(b) & mask == u32::from(a) & mask
            }
            (IpAddr::V6(b), IpAddr::V6(a)) => {
                let mask = if self.prefix == 0 { 0 } else { u128::MAX << (128 - u32::from(self.prefix)) };
                u128::from(b) & mask == u128::from(a) & mask
            }
            _ => false,
        }
    }
}

/// A trusted proxy entry that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a trusted proxy address or network: {0}")]
pub struct ProxyParseError(String);

impl FromStr for Net {
    type Err = ProxyParseError;

    fn from_str(s: &str) -> Result<Net, ProxyParseError> {
        let bad = || ProxyParseError(s.to_owned());
        let s = s.trim();
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p.parse::<u8>().map_err(|_| bad())?)),
            None => (s, None),
        };
        let base = canonical(addr.parse::<IpAddr>().map_err(|_| bad())?);
        let max = if base.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        // A /0 would trust the whole internet: that is a typo, not a policy.
        if prefix == 0 || prefix > max {
            return Err(bad());
        }
        Ok(Net { base, prefix })
    }
}

/// The set of proxies whose `X-Forwarded-For` is believed. Empty by default: nothing is trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies {
    nets: Vec<Net>,
}

/// IPv4-mapped IPv6 (`::ffff:a.b.c.d`) is the IPv4 address: a dual-stack socket reports peers that way.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// One header entry as an address: bare, with a port, or bracketed.
fn parse_entry(entry: &str) -> Option<IpAddr> {
    let entry = entry.trim();
    if let Ok(ip) = entry.parse::<IpAddr>() {
        return Some(canonical(ip));
    }
    if let Some(rest) = entry.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        if !(after.is_empty() || (after.starts_with(':') && after[1..].parse::<u16>().is_ok())) {
            return None;
        }
        return inside.parse::<Ipv6Addr>().ok().map(|v6| canonical(IpAddr::V6(v6)));
    }
    // `1.2.3.4:5` (a bare IPv6 with colons was handled above, so a single colon is a port).
    let (host, port) = entry.rsplit_once(':')?;
    port.parse::<u16>().ok()?;
    host.parse::<Ipv4Addr>().ok().map(IpAddr::V4)
}

impl TrustedProxies {
    /// Nothing is trusted: the socket peer is the client (the behaviour before this list existed).
    #[must_use]
    pub const fn none() -> TrustedProxies {
        TrustedProxies { nets: Vec::new() }
    }

    /// From entries such as `127.0.0.1`, `::1` or `10.0.0.0/8`. A bad entry is an error: a typo must not silently
    /// leave the limiter shared (or trust too much).
    ///
    /// # Errors
    /// An entry that is not an address or a network, or a `/0`.
    pub fn parse<S: AsRef<str>>(entries: &[S]) -> Result<TrustedProxies, ProxyParseError> {
        let nets = entries.iter().map(|e| e.as_ref().parse::<Net>()).collect::<Result<Vec<_>, _>>()?;
        Ok(TrustedProxies { nets })
    }

    /// True when no proxy is trusted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nets.is_empty()
    }

    /// True when `ip` is a trusted proxy.
    #[must_use]
    pub fn is_trusted(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        self.nets.iter().any(|n| n.contains(ip))
    }

    /// The client address for a socket `peer` and the values of every `X-Forwarded-For` header, in the order received.
    /// An untrusted peer is its own client, whatever the header says.
    #[must_use]
    pub fn client_ip(&self, peer: IpAddr, forwarded: &[&str]) -> IpAddr {
        let peer = canonical(peer);
        if !self.is_trusted(peer) {
            return peer;
        }
        let mut current = peer;
        // Right to left across the header lines, then across the commas of a line.
        let entries = forwarded.iter().rev().flat_map(|line| line.rsplit(',')).take(MAX_HOPS);
        for entry in entries {
            let Some(ip) = parse_entry(entry) else { return current };
            if self.is_trusted(ip) {
                current = ip;
            } else {
                return ip;
            }
        }
        current
    }

    /// [`Self::client_ip`] for an HTTP request.
    #[must_use]
    pub fn client_ip_http(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        if !self.is_trusted(peer) {
            return canonical(peer);
        }
        let lines: Vec<&str> = headers.get_all(FORWARDED_FOR).iter().filter_map(|v| v.to_str().ok()).collect();
        self.client_ip(peer, &lines)
    }

    /// [`Self::client_ip`] for a gRPC call (the header travels as metadata).
    #[must_use]
    pub fn client_ip_grpc(&self, peer: IpAddr, metadata: &tonic::metadata::MetadataMap) -> IpAddr {
        if !self.is_trusted(peer) {
            return canonical(peer);
        }
        let lines: Vec<&str> = metadata.get_all(FORWARDED_FOR).iter().filter_map(|v| v.to_str().ok()).collect();
        self.client_ip(peer, &lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn loopback() -> TrustedProxies {
        TrustedProxies::parse(&["127.0.0.1", "::1"]).unwrap()
    }

    #[test]
    fn the_default_list_trusts_nobody_and_keeps_the_peer() {
        let none = TrustedProxies::none();
        assert!(none.is_empty());
        assert_eq!(none.client_ip(ip("127.0.0.1"), &["203.0.113.9"]), ip("127.0.0.1"));
    }

    #[test]
    fn a_trusted_peer_gives_the_client_of_the_header() {
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["203.0.113.9"]), ip("203.0.113.9"));
        assert_eq!(loopback().client_ip(ip("::1"), &["2001:db8::7"]), ip("2001:db8::7"));
    }

    #[test]
    fn an_untrusted_peer_cannot_spoof_the_header() {
        // A client that reaches the service directly and claims to be someone else.
        assert_eq!(loopback().client_ip(ip("198.51.100.4"), &["203.0.113.9"]), ip("198.51.100.4"));
        // Even when the header names a trusted proxy.
        assert_eq!(loopback().client_ip(ip("198.51.100.4"), &["127.0.0.1"]), ip("198.51.100.4"));
    }

    #[test]
    fn a_forged_left_part_cannot_move_the_key() {
        // The client sent "198.51.100.77"; the proxy appended the address it really saw.
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["198.51.100.77, 203.0.113.9"]), ip("203.0.113.9"));
        // Several header lines: the last line is the nearest proxy's.
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["198.51.100.77", "203.0.113.9"]), ip("203.0.113.9"));
    }

    #[test]
    fn trusted_hops_on_the_right_are_skipped() {
        let proxies = TrustedProxies::parse(&["127.0.0.1", "10.0.0.0/8"]).unwrap();
        assert_eq!(proxies.client_ip(ip("127.0.0.1"), &["203.0.113.9, 10.1.2.3"]), ip("203.0.113.9"));
        // Only trusted entries: the last trusted hop is the best we can say.
        assert_eq!(proxies.client_ip(ip("127.0.0.1"), &["10.9.9.9, 10.1.2.3"]), ip("10.9.9.9"));
    }

    #[test]
    fn a_garbage_entry_stops_the_walk() {
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["203.0.113.9, unknown"]), ip("127.0.0.1"));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["not-an-ip"]), ip("127.0.0.1"));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &[""]), ip("127.0.0.1"));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &[]), ip("127.0.0.1"));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &["203.0.113.9,"]), ip("127.0.0.1"));
    }

    #[test]
    fn ports_brackets_and_mapped_addresses_give_one_key() {
        let p = loopback();
        assert_eq!(p.client_ip(ip("127.0.0.1"), &["203.0.113.9:5555"]), ip("203.0.113.9"));
        assert_eq!(p.client_ip(ip("127.0.0.1"), &["[2001:db8::7]:5555"]), ip("2001:db8::7"));
        assert_eq!(p.client_ip(ip("127.0.0.1"), &["[2001:db8::7]"]), ip("2001:db8::7"));
        assert_eq!(p.client_ip(ip("127.0.0.1"), &["::ffff:203.0.113.9"]), ip("203.0.113.9"));
        // A dual-stack socket reports the loopback proxy as a mapped address.
        assert_eq!(p.client_ip(ip("::ffff:127.0.0.1"), &["203.0.113.9"]), ip("203.0.113.9"));
        assert_eq!(p.client_ip(ip("127.0.0.1"), &["[2001:db8::7]:99999"]), ip("127.0.0.1"));
    }

    #[test]
    fn a_very_long_header_is_read_from_the_right_only() {
        let long = format!("{}203.0.113.9", "x,".repeat(10_000));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &[long.as_str()]), ip("203.0.113.9"));
        // More trusted hops than the cap: the walk stops at the cap and never reads the forged left side.
        let many = format!("198.51.100.66{}", ",127.0.0.1".repeat(MAX_HOPS + 2));
        assert_eq!(loopback().client_ip(ip("127.0.0.1"), &[many.as_str()]), ip("127.0.0.1"));
    }

    #[test]
    fn entries_are_validated() {
        assert!(TrustedProxies::parse(&["0.0.0.0/0"]).is_err(), "a /0 trusts everybody");
        assert!(TrustedProxies::parse(&["::/0"]).is_err());
        assert!(TrustedProxies::parse(&["10.0.0.0/33"]).is_err());
        assert!(TrustedProxies::parse(&["example.org"]).is_err());
        assert!(TrustedProxies::parse(&["10.0.0.1/x"]).is_err());
        let p = TrustedProxies::parse(&["fd00::/8", "10.1.0.0/16"]).unwrap();
        assert!(p.is_trusted(ip("fd12::1")) && p.is_trusted(ip("10.1.200.3")));
        assert!(!p.is_trusted(ip("10.2.0.1")) && !p.is_trusted(ip("fe80::1")));
    }

    #[test]
    fn http_headers_are_read_line_by_line() {
        let mut h = HeaderMap::new();
        h.append(FORWARDED_FOR, "198.51.100.77".parse().unwrap());
        h.append(FORWARDED_FOR, "203.0.113.9".parse().unwrap());
        assert_eq!(loopback().client_ip_http(ip("127.0.0.1"), &h), ip("203.0.113.9"));
        assert_eq!(loopback().client_ip_http(ip("198.51.100.4"), &h), ip("198.51.100.4"));
    }

    #[test]
    fn grpc_metadata_is_read_like_a_header() {
        let mut m = tonic::metadata::MetadataMap::new();
        m.append(FORWARDED_FOR, "198.51.100.77".parse().unwrap());
        m.append(FORWARDED_FOR, "203.0.113.9".parse().unwrap());
        assert_eq!(loopback().client_ip_grpc(ip("127.0.0.1"), &m), ip("203.0.113.9"));
        assert_eq!(loopback().client_ip_grpc(ip("198.51.100.4"), &m), ip("198.51.100.4"));
    }
}
