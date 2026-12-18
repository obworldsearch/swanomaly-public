//! Per-network defaults (ADR 0020): ports, DNS seeds and hard-coded boot nodes (§6.17).
//!
//! The seed domains are placeholders until the founder chooses the domain names (D-02). They
//! use the reserved `.invalid` top-level domain (RFC 6761), which never resolves, so no node
//! ever queries a name that someone else could register. Boot node lists fill in when the seed
//! infrastructure exists.

use std::net::SocketAddr;

use swanomaly_p2p::Multiaddr;
use swanomaly_primitives::Network;

/// Default ports of a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    /// P2P (TCP and QUIC).
    pub p2p: u16,
    /// JSON-RPC.
    pub rpc: u16,
    /// gRPC.
    pub grpc: u16,
}

/// Default ports (devnet ports from ADR 0014).
#[must_use]
pub const fn ports(network: Network) -> Ports {
    match network {
        Network::Mainnet => Ports { p2p: 18_600, rpc: 18_545, grpc: 18_546 },
        Network::Testnet => Ports { p2p: 38_600, rpc: 38_545, grpc: 38_546 },
        Network::Devnet => Ports { p2p: 28_600, rpc: 28_545, grpc: 28_546 },
    }
}

/// DNS seed domains (placeholders until D-02 is decided).
#[must_use]
pub const fn dns_seeds(network: Network) -> &'static [&'static str] {
    match network {
        Network::Mainnet => {
            &["seed1.mainnet.swanomaly.invalid", "seed2.mainnet.swanomaly.invalid", "seed3.mainnet.swanomaly.invalid"]
        }
        Network::Testnet => &["seed1.testnet.swanomaly.invalid", "seed2.testnet.swanomaly.invalid"],
        Network::Devnet => &[],
    }
}

/// Hard-coded boot nodes, `/p2p/<peer id>` included (empty until the seed infrastructure exists).
#[must_use]
pub const fn boot_nodes(network: Network) -> &'static [&'static str] {
    match network {
        Network::Mainnet | Network::Testnet | Network::Devnet => &[],
    }
}

/// True for a placeholder domain that must not be queried.
#[must_use]
pub fn is_placeholder(domain: &str) -> bool {
    domain.trim_end_matches('.').ends_with(".invalid")
}

/// Turns resolved socket addresses into TCP and QUIC multiaddrs.
#[must_use]
pub fn seed_multiaddrs(resolved: &[SocketAddr]) -> Vec<Multiaddr> {
    let mut out = Vec::with_capacity(resolved.len() * 2);
    for a in resolved {
        let (ip, port) = (a.ip(), a.port());
        let proto = if ip.is_ipv4() { "ip4" } else { "ip6" };
        for text in [format!("/{proto}/{ip}/tcp/{port}"), format!("/{proto}/{ip}/udp/{port}/quic-v1")] {
            if let Ok(m) = text.parse() {
                out.push(m);
            }
        }
    }
    out
}

/// Resolves seed domains (A and AAAA through the system resolver, DNSSEC-validated where the
/// resolver validates) to dialable addresses. Placeholders are skipped.
pub async fn resolve_seeds(domains: &[String], port: u16) -> Vec<Multiaddr> {
    let mut resolved = Vec::new();
    for domain in domains {
        if is_placeholder(domain) {
            tracing::info!(%domain, "DNS seed is a placeholder until the domain names are chosen (D-02); skipped");
            continue;
        }
        match tokio::net::lookup_host((domain.as_str(), port)).await {
            Ok(addrs) => {
                let addrs: Vec<SocketAddr> = addrs.collect();
                tracing::info!(%domain, count = addrs.len(), "DNS seed resolved");
                resolved.extend(addrs);
            }
            Err(e) => tracing::warn!(%domain, error = %e, "DNS seed did not resolve"),
        }
    }
    resolved.sort_unstable();
    resolved.dedup();
    seed_multiaddrs(&resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_distinct_and_placeholders_never_resolve() {
        let all = [Network::Mainnet, Network::Testnet, Network::Devnet];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(ports(*a).p2p, ports(*b).p2p);
            }
        }
        assert_eq!(ports(Network::Devnet), Ports { p2p: 28_600, rpc: 28_545, grpc: 28_546 }, "ADR 0014");
        assert!(dns_seeds(Network::Mainnet).iter().all(|d| is_placeholder(d)), "D-02 not decided");
        assert!(!is_placeholder("seed.example.org"));
        assert!(is_placeholder("seed.swanomaly.invalid."));
        let m = seed_multiaddrs(&["203.0.113.5:18600".parse().unwrap(), "[2001:db8::1]:18600".parse().unwrap()]);
        assert_eq!(m.len(), 4);
        assert_eq!(m[0].to_string(), "/ip4/203.0.113.5/tcp/18600");
        assert_eq!(m[3].to_string(), "/ip6/2001:db8::1/udp/18600/quic-v1");
    }

    #[tokio::test]
    async fn placeholders_are_not_queried() {
        let domains: Vec<String> = dns_seeds(Network::Testnet).iter().map(ToString::to_string).collect();
        assert_eq!(resolve_seeds(&domains, 38_600).await, Vec::<Multiaddr>::new());
    }
}
