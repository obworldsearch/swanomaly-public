//! Who may use the pool's replay slots (review 2026-12-19, P-4).
//!
//! A replay is the costly step of a pool share, and there are few slots. A fake share passes the hash test (a few hashes of work) and then
//! takes a slot to be refused. The gate keeps one client from holding every slot and from refusing honest workers for ever:
//!
//! * a client (an IPv4 address, or the /64 of an IPv6 one) holds at most `per_client` slots at once;
//! * a share refused **after** its replay is a strike against its client; [`STRIKES_TO_BAN`] strikes inside [`STRIKE_WINDOW`] ban the client
//!   from the replay for [`BAN`], and its shares are turned away before they cost anything;
//! * a client that sends a verified share is forgiven its strikes.
//!
//! Many addresses still defeat a per-address limit: a botnet that pays the hash test for each fake share can still occupy the slots. The gate
//! makes that cost a fleet and not one machine; it does not make it impossible.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swanomaly_rpc::connections::client_group;

/// Strikes that ban a client.
pub const STRIKES_TO_BAN: u32 = 5;
/// The strikes are counted over this long.
pub const STRIKE_WINDOW: Duration = Duration::from_secs(600);
/// How long a ban lasts.
pub const BAN: Duration = Duration::from_secs(600);
/// Entries kept before the old ones are dropped.
const MAX_ENTRIES: usize = 50_000;

#[derive(Debug, Default)]
struct Client {
    in_flight: usize,
    strikes: u32,
    window_start: Option<Instant>,
    banned_until: Option<Instant>,
}

/// Why a share is turned away before its replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turned {
    /// The client sent too many refused shares lately.
    Banned,
    /// The client already holds all the slots it may.
    TooMany,
}

/// The gate.
#[derive(Debug)]
pub struct Gate {
    per_client: usize,
    clients: Mutex<HashMap<IpAddr, Client>>,
}

/// A slot held by a client; released when dropped.
#[derive(Debug)]
pub struct Slot {
    gate: Arc<Gate>,
    client: Option<IpAddr>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let Some(ip) = self.client else { return };
        let Ok(mut clients) = self.gate.clients.lock() else { return };
        if let Some(c) = clients.get_mut(&ip) {
            c.in_flight = c.in_flight.saturating_sub(1);
        }
    }
}

impl Gate {
    /// A gate that lets one client hold `per_client` slots at once.
    #[must_use]
    pub fn new(per_client: usize) -> Arc<Gate> {
        Arc::new(Gate { per_client: per_client.max(1), clients: Mutex::new(HashMap::new()) })
    }

    /// Takes a slot for `client` (`None`: the peer address is unknown, nothing is counted).
    ///
    /// # Errors
    /// The client is banned or holds too many slots.
    pub fn enter(self: &Arc<Self>, client: Option<IpAddr>, now: Instant) -> Result<Slot, Turned> {
        let Some(ip) = client.map(client_group) else { return Ok(Slot { gate: Arc::clone(self), client: None }) };
        let Ok(mut clients) = self.clients.lock() else { return Err(Turned::TooMany) };
        if clients.len() >= MAX_ENTRIES {
            clients.retain(|_, c| {
                c.in_flight > 0
                    || c.banned_until.is_some_and(|t| t > now)
                    || c.window_start.is_some_and(|s| now.duration_since(s) < STRIKE_WINDOW)
            });
        }
        let c = clients.entry(ip).or_default();
        if c.banned_until.is_some_and(|t| t > now) {
            return Err(Turned::Banned);
        }
        if c.in_flight >= self.per_client {
            return Err(Turned::TooMany);
        }
        c.in_flight += 1;
        Ok(Slot { gate: Arc::clone(self), client: Some(ip) })
    }

    /// A share of `slot`'s client was refused after its replay.
    pub fn strike(&self, slot: &Slot, now: Instant) {
        let Some(ip) = slot.client else { return };
        let Ok(mut clients) = self.clients.lock() else { return };
        let c = clients.entry(ip).or_default();
        if c.window_start.is_none_or(|s| now.duration_since(s) >= STRIKE_WINDOW) {
            c.window_start = Some(now);
            c.strikes = 0;
        }
        c.strikes += 1;
        if c.strikes >= STRIKES_TO_BAN {
            c.banned_until = Some(now + BAN);
            c.strikes = 0;
            c.window_start = None;
            tracing::warn!(client = %ip, "a client sent too many refused shares: no replay for it for a while");
        }
    }

    /// A share of `slot`'s client was verified: its strikes are forgiven.
    pub fn forgive(&self, slot: &Slot) {
        let Some(ip) = slot.client else { return };
        let Ok(mut clients) = self.clients.lock() else { return };
        if let Some(c) = clients.get_mut(&ip) {
            c.strikes = 0;
            c.window_start = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::unnecessary_wraps)]
    fn ip(n: u8) -> Option<IpAddr> {
        Some(IpAddr::from([10, 0, 0, n]))
    }

    #[test]
    fn a_client_holds_at_most_its_share_of_the_slots_and_gives_them_back() {
        let gate = Gate::new(2);
        let now = Instant::now();
        let a = gate.enter(ip(1), now).unwrap();
        let b = gate.enter(ip(1), now).unwrap();
        assert_eq!(gate.enter(ip(1), now).unwrap_err(), Turned::TooMany);
        // Another client is not affected.
        let _c = gate.enter(ip(2), now).unwrap();
        drop(a);
        let _again = gate.enter(ip(1), now).unwrap();
        drop(b);
    }

    #[test]
    fn five_refused_shares_ban_the_client_for_a_while_and_a_verified_one_forgives() {
        let gate = Gate::new(2);
        let t0 = Instant::now();
        for _ in 0..4 {
            let s = gate.enter(ip(1), t0).unwrap();
            gate.strike(&s, t0);
        }
        // A verified share forgives the four strikes.
        let s = gate.enter(ip(1), t0).unwrap();
        gate.forgive(&s);
        drop(s);
        for _ in 0..4 {
            let s = gate.enter(ip(1), t0).unwrap();
            gate.strike(&s, t0);
        }
        assert!(gate.enter(ip(1), t0).is_ok(), "four strikes are not a ban");
        let s = gate.enter(ip(1), t0).unwrap();
        gate.strike(&s, t0);
        drop(s);
        assert_eq!(gate.enter(ip(1), t0).unwrap_err(), Turned::Banned);
        assert!(gate.enter(ip(2), t0).is_ok(), "the ban is for this client only");
        assert!(gate.enter(ip(1), t0 + BAN + Duration::from_secs(1)).is_ok(), "and it ends");
    }

    #[test]
    fn old_strikes_expire() {
        let gate = Gate::new(2);
        let t0 = Instant::now();
        for _ in 0..4 {
            let s = gate.enter(ip(1), t0).unwrap();
            gate.strike(&s, t0);
        }
        let later = t0 + STRIKE_WINDOW + Duration::from_secs(1);
        let s = gate.enter(ip(1), later).unwrap();
        gate.strike(&s, later);
        drop(s);
        assert!(gate.enter(ip(1), later).is_ok());
    }

    #[test]
    fn an_ipv6_client_is_its_whole_64() {
        let gate = Gate::new(1);
        let now = Instant::now();
        let a: IpAddr = "2001:db8::1".parse().unwrap();
        let b: IpAddr = "2001:db8::2".parse().unwrap();
        let _held = gate.enter(Some(a), now).unwrap();
        assert_eq!(gate.enter(Some(b), now).unwrap_err(), Turned::TooMany);
    }
}
