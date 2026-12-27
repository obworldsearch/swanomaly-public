//! Per-network defaults (ADR 0020): ports, DNS seeds and hard-coded boot nodes (§6.17).
//!
//! The mainnet seeds are names of the project's own domain; each resolves to a host that serves the mainnet p2p port, and no
//! address or peer id is written here. The testnet is closed: its names use the reserved `.invalid` top-level domain
//! (RFC 6761), which never resolves and is never queried. Boot node lists stay empty while no peer id is published.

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

/// DNS seed domains.
#[must_use]
pub const fn dns_seeds(network: Network) -> &'static [&'static str] {
    match network {
        Network::Mainnet => &[
            "node-uk.swanomaly.org",
            "node-us-east.swanomaly.org",
            "node-us-central.swanomaly.org",
            "node-japan.swanomaly.org",
        ],
        Network::Testnet => &["seed1.testnet.swanomaly.invalid", "seed2.testnet.swanomaly.invalid"],
        Network::Devnet => &[],
    }
}

/// Hard-coded boot nodes, `/p2p/<peer id>` included (empty while no peer id is published).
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
/// resolver validates) to dialable addresses. Placeholders are skipped. A name that does not resolve now (no network yet, a
/// resolver outage) is kept as a `/dns` address: the transport resolves it again at every redial, so the node does not need a
/// restart.
pub async fn resolve_seeds(domains: &[String], port: u16) -> Vec<Multiaddr> {
    let mut resolved = Vec::new();
    let mut later = Vec::new();
    for domain in domains {
        if is_placeholder(domain) {
            tracing::info!(%domain, "DNS seed is a placeholder; skipped");
            continue;
        }
        match tokio::net::lookup_host((domain.as_str(), port)).await {
            Ok(addrs) => {
                let addrs: Vec<SocketAddr> = addrs.collect();
                tracing::info!(%domain, count = addrs.len(), "DNS seed resolved");
                resolved.extend(addrs);
            }
            Err(e) => {
                tracing::warn!(%domain, error = %e, "DNS seed did not resolve: tried again while the node has no peer");
                later.extend(name_multiaddrs(domain, port));
            }
        }
    }
    resolved.sort_unstable();
    resolved.dedup();
    let mut out = seed_multiaddrs(&resolved);
    out.append(&mut later);
    out
}

/// The TCP and QUIC multiaddrs of a name, resolved by the transport when dialled.
fn name_multiaddrs(domain: &str, port: u16) -> Vec<Multiaddr> {
    let name = domain.trim_end_matches('.');
    [format!("/dns/{name}/tcp/{port}"), format!("/dns/{name}/udp/{port}/quic-v1")]
        .iter()
        .filter_map(|text| text.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_distinct_and_mainnet_seeds_are_real_names() {
        let all = [Network::Mainnet, Network::Testnet, Network::Devnet];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(ports(*a).p2p, ports(*b).p2p);
            }
        }
        assert_eq!(ports(Network::Devnet), Ports { p2p: 28_600, rpc: 28_545, grpc: 28_546 }, "ADR 0014");
        assert_eq!(dns_seeds(Network::Mainnet).len(), 4);
        for d in dns_seeds(Network::Mainnet) {
            assert!(!is_placeholder(d) && d.ends_with(".swanomaly.org"), "{d}");
        }
        assert!(dns_seeds(Network::Testnet).iter().all(|d| is_placeholder(d)), "the testnet is closed");
        assert!(!is_placeholder("seed.example.org"));
        assert!(is_placeholder("seed.swanomaly.invalid."));
        let m = seed_multiaddrs(&["203.0.113.5:18600".parse().unwrap(), "[2001:db8::1]:18600".parse().unwrap()]);
        assert_eq!(m.len(), 4);
        assert_eq!(m[0].to_string(), "/ip4/203.0.113.5/tcp/18600");
        assert_eq!(m[3].to_string(), "/ip6/2001:db8::1/udp/18600/quic-v1");
    }

    #[tokio::test]
    async fn a_name_that_does_not_resolve_yet_is_dialled_by_name() {
        let got = resolve_seeds(&["no-such-seed.test".to_owned()], 18_600).await;
        let text: Vec<String> = got.iter().map(ToString::to_string).collect();
        assert_eq!(text, ["/dns/no-such-seed.test/tcp/18600", "/dns/no-such-seed.test/udp/18600/quic-v1"]);
    }

    #[tokio::test]
    async fn placeholders_are_not_queried() {
        let domains: Vec<String> = dns_seeds(Network::Testnet).iter().map(ToString::to_string).collect();
        assert_eq!(resolve_seeds(&domains, 38_600).await, Vec::<Multiaddr>::new());
    }
}
