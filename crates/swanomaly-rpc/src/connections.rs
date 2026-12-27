//! A cap on OPEN long-lived connections (WebSocket streams), in total and per client address (review findings A-2 and A-5).
//!
//! The request limiter counts requests, not sockets: a client can open hundreds of idle sockets and spend no tokens. This
//! counts the sockets. A permit is held for the life of the connection and returns its slot when dropped, whatever way the
//! connection ends. The table holds one entry per client that has a slot open, so it never exceeds the total cap.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// The client a connection counts for: its IPv4 address, or the /64 of an IPv6 one. A client of an IPv6 network owns the whole /64 (2^64
/// addresses), so a cap or a rate limit on full addresses is no limit at all (review 2026-12-19). An IPv4-mapped IPv6 address is its IPv4.
#[must_use]
pub fn client_group(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let mut octets = v6.octets();
            octets[8..].fill(0);
            IpAddr::V6(octets.into())
        }
    }
}

/// Open-connection counters.
#[derive(Debug)]
pub struct ConnectionCap {
    max_total: usize,
    max_per_ip: usize,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    total: usize,
    per_ip: BTreeMap<IpAddr, usize>,
}

/// One open connection. Dropping it frees the slot.
#[derive(Debug)]
pub struct ConnectionPermit {
    cap: Arc<ConnectionCap>,
    ip: IpAddr,
}

impl ConnectionCap {
    /// A cap of `max_total` open connections, at most `max_per_ip` from one client address.
    #[must_use]
    pub fn new(max_total: usize, max_per_ip: usize) -> Arc<ConnectionCap> {
        Arc::new(ConnectionCap { max_total, max_per_ip, state: Mutex::new(State::default()) })
    }

    /// A slot for `ip`, or `None` when the total or the per-address cap is reached.
    #[must_use]
    pub fn try_open(self: &Arc<Self>, ip: IpAddr) -> Option<ConnectionPermit> {
        let ip = client_group(ip);
        let mut state = self.state.lock().ok()?;
        if state.total >= self.max_total {
            return None;
        }
        let mine = state.per_ip.get(&ip).copied().unwrap_or(0);
        if mine >= self.max_per_ip {
            return None;
        }
        state.total += 1;
        state.per_ip.insert(ip, mine + 1);
        Some(ConnectionPermit { cap: Arc::clone(self), ip })
    }

    /// Connections open now.
    #[must_use]
    pub fn open(&self) -> usize {
        self.state.lock().map_or(0, |s| s.total)
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let Ok(mut state) = self.cap.state.lock() else { return };
        state.total = state.total.saturating_sub(1);
        if let Some(n) = state.per_ip.get_mut(&self.ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                state.per_ip.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn one_address_cannot_take_more_than_its_share() {
        let cap = ConnectionCap::new(10, 2);
        let a = cap.try_open(ip("203.0.113.1")).unwrap();
        let _b = cap.try_open(ip("203.0.113.1")).unwrap();
        assert!(cap.try_open(ip("203.0.113.1")).is_none());
        // Another client is not affected.
        assert!(cap.try_open(ip("203.0.113.2")).is_some());
        drop(a);
        assert!(cap.try_open(ip("203.0.113.1")).is_some(), "a closed connection frees its slot");
    }

    #[test]
    fn the_total_is_capped_and_the_table_is_emptied_when_connections_close() {
        let cap = ConnectionCap::new(3, 3);
        let permits: Vec<_> = (1..=3).map(|i| cap.try_open(ip(&format!("198.51.100.{i}"))).unwrap()).collect();
        assert!(cap.try_open(ip("198.51.100.9")).is_none(), "total cap");
        assert_eq!(cap.open(), 3);
        drop(permits);
        assert_eq!(cap.open(), 0);
        assert!(cap.state.lock().unwrap().per_ip.is_empty(), "no entry is kept for a client with no open connection");
    }
}

#[cfg(test)]
mod ipv6_tests {
    use super::*;

    /// A client of an IPv6 network owns a whole /64 (2^64 addresses): counting full addresses gave one machine as many slots as it had
    /// sockets (F1 of the 2026-12-19 relay review).
    #[test]
    fn the_addresses_of_one_ipv6_64_share_one_client_slot_count() {
        let cap = ConnectionCap::new(100, 2);
        let a = cap.try_open("2001:db8:1:2::1".parse().unwrap()).unwrap();
        let _b = cap.try_open("2001:db8:1:2:ffff::7".parse().unwrap()).unwrap();
        assert!(
            cap.try_open("2001:db8:1:2:abcd::9".parse().unwrap()).is_none(),
            "same /64: the per-client cap applies"
        );
        assert!(cap.try_open("2001:db8:1:3::1".parse().unwrap()).is_some(), "another /64 is another client");
        drop(a);
        assert!(
            cap.try_open("2001:db8:1:2::5".parse().unwrap()).is_some(),
            "a closed connection frees the slot of the /64"
        );
    }

    #[test]
    fn an_ipv4_mapped_ipv6_address_counts_as_its_ipv4_address() {
        assert_eq!(client_group("::ffff:203.0.113.9".parse().unwrap()), "203.0.113.9".parse::<IpAddr>().unwrap());
        assert_eq!(client_group("203.0.113.9".parse().unwrap()), "203.0.113.9".parse::<IpAddr>().unwrap());
    }
}
