//! The `swanomaly-link` command: `verify` and `collect` refuse a claim whose addresses are not in their canonical spelling (review
//! 2026-12-19, L-4). Public test phrase only; nothing leaves the machine.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test: a failure is the report")]

use std::path::PathBuf;
use std::process::Command;

use swanomaly_desktop_core::link::{Claim, sign_claim};
use swanomaly_primitives::{Address, Network};

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swanomaly-link-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &std::path::Path, name: &str, claim: &Claim) {
    std::fs::write(dir.join(name), serde_json::to_string_pretty(claim).unwrap()).unwrap();
}

fn mainnet(n: u8) -> String {
    Address::from_ed25519_public_key(&[n; 32]).encode(Network::Mainnet).unwrap()
}

fn link(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_swanomaly-link")).args(args).output().unwrap()
}

#[test]
fn collect_keeps_the_canonical_claim_and_refuses_the_spelling_variants() {
    let dir = scratch("collect");
    let good = sign_claim(PHRASE, 0, true, &mainnet(1)).unwrap();
    write(&dir, "good.json", &good);
    // The same signed claim, copied with white space in front of the testnet address, with a trailing newline on the mainnet one,
    // and with the mainnet address in capitals.
    let mut spaced = good.clone();
    spaced.testnet_address = format!(" {}", good.testnet_address);
    write(&dir, "spaced.json", &spaced);
    let mut newline = good.clone();
    newline.mainnet_address = format!("{}\n", good.mainnet_address);
    write(&dir, "newline.json", &newline);
    let mut upper = good.clone();
    upper.mainnet_address = good.mainnet_address.to_uppercase();
    write(&dir, "upper.json", &upper);
    let out = dir.join("linked.json");
    let result = link(&["collect".as_ref(), dir.as_os_str(), "--out".as_ref(), out.as_os_str()]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(doc["links"].as_array().unwrap().len(), 1, "{doc}");
    assert_eq!(doc["links"][0]["testnet_address"], good.testnet_address.as_str());
    assert_eq!(doc["links"][0]["mainnet_address"], good.mainnet_address.as_str());
    assert_eq!(doc["refused_files"], 3, "{doc}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn verify_fails_on_a_spelling_variant() {
    let dir = scratch("verify");
    let good = sign_claim(PHRASE, 0, false, &mainnet(2)).unwrap();
    write(&dir, "good.json", &good);
    let mut spaced = good.clone();
    spaced.testnet_address = format!("{} ", good.testnet_address);
    write(&dir, "spaced.json", &spaced);
    let ok = link(&["verify".as_ref(), dir.join("good.json").as_os_str()]);
    assert!(ok.status.success());
    let bad = link(&["verify".as_ref(), dir.join("spaced.json").as_os_str()]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stdout).contains("FAIL"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The mainnet address of the all-"abandon ... art" phrase, hybrid, accounts 0 and 1: the same strings are pinned in the TypeScript wallet
/// (`packages/wallet/test/hybrid.test.ts`), so the link tool and every wallet agree on what `--same-words` pays.
const SAME_WORDS_0: &str = "swnm1qxm2k6eyd6hluwg6lzhz99gzz4c8dj9mkvuhwapa";
const SAME_WORDS_1: &str = "swnm1q8e27rap5yxlm4a58c4gujhlfkx2673qfupv74lh";

#[test]
fn same_words_gives_the_address_a_mainnet_wallet_shows() {
    assert_eq!(swanomaly_desktop_core::link::same_words_mainnet_address(PHRASE, 0).unwrap(), SAME_WORDS_0);
    assert_eq!(swanomaly_desktop_core::link::same_words_mainnet_address(PHRASE, 1).unwrap(), SAME_WORDS_1);
    assert!(swanomaly_desktop_core::link::same_words_mainnet_address("not a phrase", 0).is_err());
}

#[test]
fn sign_with_same_words_links_to_that_address_and_refuses_both_or_neither_option() {
    use std::io::Write;
    use std::process::Stdio;
    let dir = scratch("same-words");
    let out = dir.join("claim.json");
    let run = |args: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_swanomaly-link"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command refused for its options exits before reading: the pipe may already be closed (seen as a flaky failure).
        let _ = child.stdin.take().unwrap().write_all(format!("{PHRASE}\n").as_bytes());
        child.wait_with_output().unwrap()
    };
    let ok = run(&["sign", "--same-words", "--out", out.to_str().unwrap()]);
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    let claim: Claim = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(claim.mainnet_address, SAME_WORDS_0);
    assert!(claim.testnet_address.starts_with("tswnm1"));
    let checked = link(&["verify".as_ref(), out.as_os_str()]);
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stdout));
    let both = run(&["sign", "--same-words", "--mainnet-address", &mainnet(3)]);
    assert!(!both.status.success(), "both options must be refused");
    let neither = run(&["sign"]);
    assert!(!neither.status.success(), "no option must be refused");
    let _ = std::fs::remove_dir_all(&dir);
}
