//! IP-to-AS map for outbound peer diversity (§6.17: "outbound peers are spread across /16
//! subnets and autonomous systems", ADR 0020).
//!
//! Text format, one entry per line: `<prefix>/<length> <ASN>`, for example
//! `203.0.113.0/24 64500` or `2001:db8::/32 64501`; `#` starts a comment. Operators build the file
//! from public BGP data (for example an IP-to-ASN dump). Lookups use the longest matching prefix.

use std::collections::BTreeMap;
use std::net::IpAddr;

/// Why an AS map does not load.
#[derive(Debug, thiserror::Error)]
#[error("asmap line {line}: {reason}")]
pub struct AsMapError {
    /// 1-based line number.
    pub line: usize,
    /// What is wrong.
    pub reason: &'static str,
}

/// Longest-prefix map from IP prefixes to autonomous system numbers.
#[derive(Debug, Default, Clone)]
pub struct AsMap {
    /// (prefix length, masked address) → ASN; IPv4 addresses are stored as IPv4-mapped IPv6.
    entries: BTreeMap<(u8, u128), u32>,
    lengths: Vec<u8>,
}

fn to_u128(ip: IpAddr) -> (u128, u8) {
    match ip {
        IpAddr::V4(v4) => (u128::from(v4.to_ipv6_mapped()), 96),
        IpAddr::V6(v6) => (u128::from(v6), 0),
    }
}

fn mask(value: u128, length: u8) -> u128 {
    match length {
        0 => 0,
        l if l >= 128 => value,
        l => value & (u128::MAX << (128 - u32::from(l))),
    }
}

impl AsMap {
    /// Parses the text format.
    pub fn parse(text: &str) -> Result<AsMap, AsMapError> {
        let mut map = AsMap::default();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let err = |reason| AsMapError { line: i + 1, reason };
            let mut fields = line.split_whitespace();
            let (Some(prefix), Some(asn), None) = (fields.next(), fields.next(), fields.next()) else {
                return Err(err("expected `<prefix>/<length> <ASN>`"));
            };
            let (address, length) = prefix.split_once('/').ok_or_else(|| err("prefix needs /<length>"))?;
            let ip: IpAddr = address.parse().map_err(|_| err("bad IP address"))?;
            let length: u8 = length.parse().map_err(|_| err("bad prefix length"))?;
            let max = if ip.is_ipv4() { 32 } else { 128 };
            if length > max {
                return Err(err("prefix length too long"));
            }
            let asn: u32 = asn.trim_start_matches("AS").parse().map_err(|_| err("bad AS number"))?;
            let (value, offset) = to_u128(ip);
            let full = length + offset;
            map.entries.insert((full, mask(value, full)), asn);
        }
        let mut lengths: Vec<u8> = map.entries.keys().map(|(l, _)| *l).collect();
        lengths.sort_unstable_by(|a, b| b.cmp(a));
        lengths.dedup();
        map.lengths = lengths;
        Ok(map)
    }

    /// AS number of `ip`, if a prefix covers it.
    #[must_use]
    pub fn lookup(&self, ip: IpAddr) -> Option<u32> {
        let (value, _) = to_u128(ip);
        self.lengths.iter().find_map(|l| self.entries.get(&(*l, mask(value, *l))).copied())
    }

    /// Number of prefixes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the map has no prefix.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_prefix_wins() {
        let map = AsMap::parse(
            "# test map\n203.0.0.0/8 64500\n203.0.113.0/24 AS64501  # more specific\n2001:db8::/32 64502\n2001:db8:1::/48 64503\n",
        )
        .unwrap();
        assert_eq!(map.len(), 4);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(map.lookup(ip("203.0.113.9")), Some(64501));
        assert_eq!(map.lookup(ip("203.9.9.9")), Some(64500));
        assert_eq!(map.lookup(ip("198.51.100.1")), None);
        assert_eq!(map.lookup(ip("2001:db8:1::7")), Some(64503));
        assert_eq!(map.lookup(ip("2001:db8:2::7")), Some(64502));
        assert_eq!(map.lookup(ip("::ffff:203.0.113.9")), Some(64501), "IPv4-mapped IPv6 is the same host");
    }

    #[test]
    fn bad_lines_are_reported() {
        assert_eq!(AsMap::parse("10.0.0.0 1").unwrap_err().line, 1);
        assert_eq!(AsMap::parse("\n10.0.0.0/33 1").unwrap_err().line, 2);
        assert!(AsMap::parse("10.0.0.0/8").is_err());
        assert!(AsMap::parse("10.0.0.0/8 x").is_err());
        assert!(AsMap::parse("10.0.0.0/8 1 2").is_err());
        assert!(AsMap::parse("").unwrap().is_empty());
    }
}
