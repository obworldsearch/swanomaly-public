//! The SLIP-0044 coin type is written twice: in `Network::coin_type` (desktop, pool key files) and in `packages/wallet/src/keys.ts` (web and mobile
//! wallets). One phrase must give one address everywhere, so the two must be equal; this test reads the TypeScript line and compares.

use swanomaly_primitives::Network;

fn shown(n: Network) -> String {
    n.coin_type().map_or_else(|| "null".to_owned(), |c| c.to_string())
}

#[test]
fn the_rust_and_the_typescript_wallets_use_the_same_coin_type() {
    let ts = include_str!("../../../packages/wallet/src/keys.ts");
    let line = ts.lines().find(|l| l.contains("export const COIN_TYPE")).expect("COIN_TYPE in keys.ts");
    let expected = format!(
        "{{ mainnet: {}, testnet: {}, devnet: {} }}",
        shown(Network::Mainnet),
        shown(Network::Testnet),
        shown(Network::Devnet)
    );
    assert!(line.contains(&expected), "keys.ts says `{line}`, the Rust side says `{expected}`");
}

#[test]
fn a_mainnet_coin_type_is_a_non_hardened_value_below_two_to_the_31() {
    if let Some(c) = Network::Mainnet.coin_type() {
        assert!(c < 0x8000_0000 && c != 0 && c != 1, "0 is Bitcoin and 1 is the test networks' value");
    }
}
