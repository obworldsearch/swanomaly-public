#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::json;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::{Address, Network};

use crate::vault::{self, SecretStore, VaultError};
use crate::wallet;
use crate::{App, AppConfig, LogBuffer, PowerProfile};

// SLIP-0010, "Test vector 1 for ed25519" (satoshilabs/slips, slip-0010.md); the same vectors
// guard @swanomaly/wallet.
const SEED: &str = "000102030405060708090a0b0c0d0e0f";
const SLIP10: [(&[u32], &str, &str); 6] = [
    (
        &[],
        "90046a93de5380a72b5e45010748567d5ea02bbf6522f979e05c0d8d8ca9fffb",
        "2b4be7f19ee27bbf30c667b642d5f4aa69fd169872f8fc3059c08ebae2eb19e7",
    ),
    (
        &[0],
        "8b59aa11380b624e81507a27fedda59fea6d0b779a778918a2fd3590e16e9c69",
        "68e0fe46dfb67e368c75379acec591dad19df3cde26e63b93a8e704f1dade7a3",
    ),
    (
        &[0, 1],
        "a320425f77d1b5c2505a6b1b27382b37368ee640e3557c315416801243552f14",
        "b1d0bad404bf35da785a64ca1ac54b2617211d2777696fbffaf208f746ae84f2",
    ),
    (
        &[0, 1, 2],
        "2e69929e00b5ab250f49c3fb1c12f252de4fed2c1db88387094a0f8c4c9ccd6c",
        "92a5b23c0b8a99e37d07df3fb9966917f5d06e02ddbd909c7e184371463e9fc9",
    ),
    (
        &[0, 1, 2, 2],
        "8f6d87f93d750e0efccda017d662a1b31a266e4a6f5993b15f5c1f07f74dd5cc",
        "30d1dc7e5fc04c31219ab25a27ae00b50f6fd66622f6e9c913253d6511d1e662",
    ),
    (
        &[0, 1, 2, 2, 1_000_000_000],
        "68789923a0cac2cd5a29172a475fe9e0fb14cd6adb5ad98a3fa70333e7afa230",
        "8f94d394a8e8fd6b1bc2f3f49f5c47e385281d5c17e65324b0f62483e37e8793",
    ),
];

#[test]
fn slip10_vector_1() {
    let seed = hex::decode(SEED).unwrap();
    for (path, chain, key) in SLIP10 {
        let n = wallet::derive(&seed, path);
        assert_eq!(hex::encode(n.chain_code.as_ref()), chain, "{path:?}");
        assert_eq!(hex::encode(n.key.as_ref()), key, "{path:?}");
    }
}

/// Shared with @swanomaly/wallet: the all-"abandon … art" phrase on devnet.
#[test]
fn phrase_vector() {
    let phrase = format!("{}art", "abandon ".repeat(23));
    let k0 = wallet::account_key(&phrase, Network::Devnet, 0).unwrap();
    assert_eq!(hex::encode(k0.public_key()), "811b322f9c28877bf9f543a8e8db1f3c4fd45a6ccc6cadf315499893d49b8299");
    assert_eq!(wallet::address_of(&k0, Network::Devnet).unwrap(), "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
    let k1 = wallet::account_key(&phrase, Network::Devnet, 1).unwrap();
    assert_eq!(wallet::address_of(&k1, Network::Devnet).unwrap(), "dswnm1qp02l6w7c309spe8jstl656e8acfdy0ynv5eklm7");
    // The mainnet path (ADR 0159, coin type 1000000) gives other keys than the test networks' and the address the pool tool and the TypeScript wallets pin.
    let m0 = wallet::account_key(&phrase, Network::Mainnet, 0).unwrap();
    assert_ne!(m0.public_key(), k0.public_key());
    assert_eq!(wallet::address_of(&m0, Network::Mainnet).unwrap(), "swnm1qqla7s8alywljd5cr9yvsugfcdvzhumjqcnhv6yc");
    assert!(wallet::is_phrase(&format!("  {}  ", phrase.to_uppercase())));
    assert!(!wallet::is_phrase(&format!("{}about", "abandon ".repeat(11))), "12 words are refused");
    assert!(!wallet::is_phrase(&format!("{}abandon", "abandon ".repeat(23))), "checksum");
    let fresh = wallet::new_phrase();
    assert!(wallet::is_phrase(&fresh));
}

#[test]
fn transfer_matches_the_node_encoding() {
    // The same transfer as swanomaly-crypto's wallet_cross_vectors, with the minimum fee.
    let key = KeyPair::from_secret(&[7; 32]);
    let to = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
    let (raw, _, fee) = wallet::signed_transfer(&key, Network::Devnet, 5, to, 123_456_789, b"hi").unwrap();
    assert_eq!(fee, u64::try_from(raw.len()).unwrap() * 10, "10 cygnets per byte of the signed transaction");
    assert!(
        wallet::signed_transfer(&key, Network::Devnet, 5, "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7r", 1, &[])
            .is_err()
    );
    assert!(wallet::signed_transfer(&key, Network::Testnet, 5, to, 1, &[]).is_err(), "devnet address on testnet");
}

#[test]
fn vault_round_trip_and_refusals() {
    let cheap = (1, 1, 256);
    let phrase = wallet::new_phrase();
    let r = vault::seal_with(&phrase, "correct horse battery", cheap).unwrap();
    assert!(!serde_json::to_string(&r).unwrap().contains(phrase.split(' ').next().unwrap()));
    assert_eq!(vault::open(&r, "correct horse battery").unwrap().as_str(), phrase.as_str());
    assert!(matches!(vault::open(&r, "wrong horse battery"), Err(VaultError::WrongPassword)));
    assert!(matches!(vault::seal_with(&phrase, "short", cheap), Err(VaultError::WeakPassword)));
    let tampered = vault::VaultRecord { t: 2, ..r.clone() };
    assert!(matches!(vault::open(&tampered, "correct horse battery"), Err(VaultError::WrongPassword)));
    assert_eq!(vault::ARGON2, (3, 4, 65_536), "RFC 9106 §4, second recommended option");

    let dir = std::env::temp_dir().join(format!("swanomaly-vault-{}", std::process::id()));
    let store = SecretStore::Dir(dir.clone());
    assert_eq!(store.load("devnet").unwrap(), None);
    store.save("devnet", &r).unwrap();
    assert_eq!(store.load("devnet").unwrap(), Some(r));
    store.forget("devnet").unwrap();
    assert_eq!(store.load("devnet").unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn power_profiles() {
    assert_eq!([PowerProfile::Quiet, PowerProfile::Balanced, PowerProfile::Max].map(|p| p.threads(16)), [4, 8, 16]);
    assert_eq!(PowerProfile::Quiet.threads(2), 1, "at least one thread");
}

/// Starting with Windows does not start mining: only the user's separate choice does, and then only for mining that was on.
#[tokio::test]
async fn mining_is_resumed_after_a_sign_in_only_if_asked_and_if_it_was_on() {
    assert!(!AppConfig::default().mine_at_sign_in, "off by default");
    let dir = std::env::temp_dir().join(format!("swanomaly-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = AppConfig { node: "http://127.0.0.1:9".into(), local_node: false, ..AppConfig::default() };
    let app =
        || App::with_default(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default(), config.clone());
    let running = async |app: &App| app.dispatch("state", json!(null)).await.unwrap()["miner"]["running"].clone();
    let first = app();
    let address = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";
    first.dispatch("wallet_payout_only", json!({ "address": address })).await.unwrap();
    first.dispatch("miner_start", json!(null)).await.unwrap();
    assert!(dir.join("resume-mining").exists());
    // Mining was on as the computer stopped, but the user did not ask for it to resume.
    drop(first);
    let second = app();
    second.resume_mining().unwrap();
    assert_eq!(running(&second).await, false, "not asked: not started");
    // Asked: the next sign-in takes mining up again and keeps trying although no node answers.
    let mut asked = second.config();
    asked.mine_at_sign_in = true;
    second.dispatch("config_save", serde_json::to_value(&asked).unwrap()).await.unwrap();
    drop(second);
    let third = app();
    third.resume_mining().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert!(third.logs.lines().iter().any(|l| l.contains("reconnecting")), "a resumed run keeps trying");
    // Stopped by the user: asked or not, the next sign-in leaves it stopped.
    third.dispatch("miner_stop", json!(null)).await.unwrap();
    assert!(!dir.join("resume-mining").exists());
    let fourth = app();
    fourth.resume_mining().unwrap();
    assert_eq!(running(&fourth).await, false, "stopped by the user: not resumed");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn commands_without_a_network() {
    let dir = std::env::temp_dir().join(format!("swanomaly-app-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let state = app.dispatch("state", json!(null)).await.unwrap();
    assert_eq!(state["wallet"]["exists"], false);
    assert_eq!(state["config"]["network"], "devnet");
    assert!(app.dispatch("miner_start", json!(null)).await.unwrap_err().contains("wallet or a payout address"));
    assert!(
        app.dispatch("wallet_payout_only", json!({ "address": "tswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qazj3rd" }))
            .await
            .is_err()
    );
    let phrase = app.dispatch("wallet_new_phrase", json!(null)).await.unwrap()["phrase"].as_str().unwrap().to_owned();
    assert_eq!(phrase.split(' ').count(), 24);
    assert!(
        app.dispatch("wallet_store", json!({ "phrase": "not a phrase", "password": "correct horse battery" }))
            .await
            .is_err()
    );
    let state =
        app.dispatch("wallet_store", json!({ "phrase": phrase, "password": "correct horse battery" })).await.unwrap();
    assert_eq!(state["wallet"]["exists"], true);
    assert_eq!(state["wallet"]["unlocked"], true);
    let address = state["wallet"]["address"].as_str().unwrap().to_owned();
    assert!(address.starts_with("dswnm1"));
    app.dispatch("wallet_lock", json!(null)).await.unwrap();
    assert!(
        app.dispatch("wallet_quote", json!({ "to": address, "amount": "1" })).await.unwrap_err().contains("locked")
    );
    assert!(
        app.dispatch("wallet_unlock", json!({ "password": "wrong horse battery" }))
            .await
            .unwrap_err()
            .contains("wrong password")
    );
    let state = app.dispatch("wallet_unlock", json!({ "password": "correct horse battery" })).await.unwrap();
    assert_eq!(state["wallet"]["unlocked"], true);
    let shown = app.dispatch("wallet_reveal", json!({ "password": "correct horse battery" })).await.unwrap();
    assert_eq!(shown["phrase"], phrase.as_str());
    // A restart reads the saved configuration and finds the vault; the key stays locked.
    let again = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let state = again.dispatch("state", json!(null)).await.unwrap();
    assert_eq!((state["wallet"]["exists"].clone(), state["wallet"]["unlocked"].clone()), (json!(true), json!(false)));
    assert_eq!(state["wallet"]["address"], address.as_str());
    assert!(again.dispatch("mainnet", json!(null)).await.unwrap_err().contains("unknown command"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn devices_settings_and_exports() {
    let dir = std::env::temp_dir().join(format!("swanomaly-devices-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let d = app.dispatch("devices", json!(null)).await.unwrap();
    assert_ne!(d["cpu"]["name"].as_str().unwrap(), "");
    assert_eq!(d["cpu"]["cores"], crate::cores());
    assert_eq!(d["settings"]["cpu_temp_limit_c"], 90);
    assert!(d["gpus"].is_array());
    assert_eq!(d["paused_for_heat"], false);
    let bad =
        json!({ "cpu_temp_limit_c": 120, "gpu_enabled": false, "gpu_power_limit_w": null, "gpu_temp_limit_c": 83 });
    assert!(app.dispatch("devices_save", bad).await.unwrap_err().contains("between 50 and 100"));
    // The processor may be turned off only when the card mines instead; old settings files (no `cpu_enabled`) keep the processor on.
    assert_eq!(d["settings"]["cpu_enabled"], true);
    let nothing = json!({ "cpu_enabled": false, "cpu_temp_limit_c": 80, "gpu_enabled": false, "gpu_power_limit_w": null, "gpu_temp_limit_c": 83 });
    assert!(app.dispatch("devices_save", nothing).await.unwrap_err().contains("nothing would mine"));
    let good = json!({ "cpu_temp_limit_c": 80, "gpu_enabled": true, "gpu_power_limit_w": 200, "gpu_temp_limit_c": 80 });
    assert_eq!(app.dispatch("devices_save", good).await.unwrap()["settings"]["cpu_temp_limit_c"], 80);
    let again = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    assert_eq!(again.dispatch("devices", json!(null)).await.unwrap()["settings"]["gpu_power_limit_w"], 200);

    // Exports: allowed names only, never an overwrite, text or base64.
    let out = dir.join("exports-test");
    let first = crate::write_new(&out, "seal-1.svg", b"<svg/>").unwrap();
    let second = crate::write_new(&out, "seal-1.svg", b"<svg/>").unwrap();
    assert_eq!(first.file_name().unwrap(), "seal-1.svg");
    assert_eq!(second.file_name().unwrap(), "seal-1-1.svg");
    for name in ["../up.csv", "a.exe", ".hidden.csv", "a b.csv", ""] {
        assert!(crate::export_name(name).is_err(), "{name}");
    }
    assert!(app.dispatch("export_save", json!({ "name": "x.png", "base64": "not base64!" })).await.is_err());
    assert!(app.dispatch("export_save", json!({ "name": "x.csv" })).await.unwrap_err().contains("either"));
    assert!(app.dispatch("update_check", json!(null)).await.unwrap_err().contains("installed app"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn hybrid_wallet_matches_the_shared_vectors() {
    // The same account as packages/wallet/test/conversion.test.ts: Ed25519 seed [7; 32].
    let key = KeyPair::from_secret(&[7; 32]);
    let hybrid = wallet::hybrid_of(&[7; 32]);
    let (create, create_id, f1) =
        wallet::signed_conversion(&key, &hybrid, Network::Devnet, 0, wallet::ConversionStep::Create).unwrap();
    let (update, _, f2) =
        wallet::signed_conversion(&key, &hybrid, Network::Devnet, 1, wallet::ConversionStep::Update).unwrap();
    assert_eq!(f1, u64::try_from(create.len()).unwrap() * 10);
    assert_eq!(f2, u64::try_from(update.len()).unwrap() * 10);
    assert!((7_000..8_000).contains(&create.len()) && (7_000..8_000).contains(&update.len()), "about 7.5 KB each");
    // A hybrid transfer keeps the account's version 0x00 address and carries about 5.4 KB.
    let to = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
    let (raw, id, fee) = wallet::signed_transfer_with(&key, Some(&hybrid), Network::Devnet, 3, to, 1_000, b"").unwrap();
    assert!((5_300..5_600).contains(&raw.len()), "{} bytes", raw.len());
    assert_eq!(fee, u64::try_from(raw.len()).unwrap() * 10);
    let ed = wallet::signed_transfer(&key, Network::Devnet, 3, to, 1_000, b"").unwrap();
    assert_ne!(id, [0; 32]);
    assert_ne!(create_id, ed.1);
    assert!(ed.0.len() < 300, "an Ed25519 payment stays small");
}

#[test]
fn conversion_phase_follows_the_chain() {
    use wallet::ConversionPhase::{Created, Hybrid, None};
    assert_eq!(wallet::conversion_phase(false, &[]), None);
    assert_eq!(wallet::conversion_phase(true, &[("transfer", 0), ("multisig_create", 1)]), Created);
    assert_eq!(
        wallet::conversion_phase(true, &[("multisig_create", 1), ("multisig_update", 2), ("transfer", 3)]),
        Hybrid
    );
    assert_eq!(wallet::conversion_phase(true, &[]), Hybrid, "a policy with no visible history is a hybrid account");
}

/// The first real testnet run failed with "Connecting to HTTPS without TLS enabled" (miner); the desktop app's own node check
/// shared the defect. An https endpoint must fail for a network reason (nothing listens here), never for a missing TLS feature.
#[tokio::test]
async fn the_node_check_of_an_https_endpoint_is_never_refused_for_a_missing_tls_feature() {
    let error = crate::node_info("https://127.0.0.1:9").await.unwrap_err();
    assert!(!error.contains("without TLS enabled"), "{error}");
}

/// A fresh install of a release build joins the public testnet over https, and the package key written in the app is a real 32-byte key.
/// The mainnet opens in the app only when every launch value is set: never half-way (a missing package key would mine nothing, a missing coin type
/// would derive the wrong addresses). While anything is missing the network is refused and says what.
#[test]
fn the_mainnet_opens_only_when_every_launch_value_is_set() {
    let missing = crate::mainnet_missing();
    let mainnet = crate::AppConfig { network: "mainnet".into(), ..crate::AppConfig::default() };
    assert_eq!(mainnet.network().is_ok(), missing.is_empty());
    assert_eq!(crate::AppConfig::public_mainnet().is_some(), missing.is_empty());
    if let Err(e) = mainnet.network() {
        for m in &missing {
            assert!(e.contains(m), "the refusal names {m}: {e}");
        }
    } else {
        let c = crate::AppConfig::public_mainnet().unwrap();
        assert!(c.node.starts_with("https://") && c.api.starts_with("https://"), "the mainnet endpoints are https");
        assert!(crate::MAINNET_PACKAGES.is_some_and(|p| p.starts_with("https://")));
    }
    // The testnet and the devnet are unaffected.
    assert!(crate::AppConfig { network: "testnet".into(), ..crate::AppConfig::default() }.network().is_ok());
}

/// The Network screen shows the mainnet from the state and saving it is refused while a launch value is missing; the refusal changes nothing.
#[tokio::test]
async fn the_state_says_whether_the_mainnet_is_open_and_a_closed_one_cannot_be_saved() {
    let dir = std::env::temp_dir().join(format!("swanomaly-mainnet-setting-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let state = app.dispatch("state", json!(null)).await.unwrap();
    let missing = crate::mainnet_missing();
    assert_eq!(state["mainnet"]["open"], json!(missing.is_empty()));
    assert_eq!(state["mainnet"]["missing"], json!(missing));
    let before = app.config().network;
    let mut config = state["config"].clone();
    config["network"] = json!("mainnet");
    let saved = app.dispatch("config_save", config.clone()).await;
    assert_eq!(saved.is_ok(), missing.is_empty(), "the mainnet is saved only when it is open");
    if let Err(e) = saved {
        assert!(e.contains("not open"), "{e}");
        assert_eq!(app.config().network, before, "a refused save changes nothing");
    }
    config["network"] = json!("no-such-network");
    assert!(app.dispatch("config_save", config).await.is_err(), "an unknown network is refused");
}

#[test]
fn the_mainnet_release_key_is_a_valid_key_and_not_the_testnets() {
    let main = crate::MAINNET_RELEASE_KEY.and_then(crate::key_from_hex).expect("the mainnet release key reads");
    let test = crate::key_from_hex(crate::TESTNET_RELEASE_KEY).unwrap();
    assert_ne!(main, test, "a testnet key must never be accepted for mainnet packages");
    // Still closed: the three addresses are not set.
    assert!(crate::mainnet_missing().iter().all(|m| !m.to_lowercase().contains("release")));
}

/// The testnet is closed: a first run is on the mainnet, open or not, and a download that carries a network folder (with its
/// node) starts with its own node.
#[test]
fn a_first_run_is_never_on_the_closed_testnet() {
    let dir = std::env::temp_dir().join(format!("swanomaly-first-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("packages")).unwrap();
    let c = crate::AppConfig::first_run(&dir);
    assert_eq!((c.network.as_str(), c.local_node), ("mainnet", false));
    // A real mainnet download: a genesis, no TEST-NETWORK file.
    std::fs::write(dir.join("genesis.json"), "{}").unwrap();
    let c = crate::AppConfig::first_run(&dir);
    assert_eq!((c.network.as_str(), c.local_node), ("mainnet", true));
    assert!(!c.node.is_empty() || crate::AppConfig::public_mainnet().is_none(), "the public node stays the fallback");
    std::fs::write(dir.join("TEST-NETWORK"), "test").unwrap();
    let c = crate::AppConfig::first_run(&dir);
    assert_eq!((c.network.as_str(), c.local_node), ("mainnet", true));
    for name in ["b.aurpkg", "a.aurpkg", "note.txt"] {
        std::fs::write(dir.join("packages").join(name), "x").unwrap();
    }
    let names: Vec<String> = swanomaly_miner::node::bundled_packages(&dir)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["a.aurpkg", "b.aurpkg"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Saved testnet settings move to an open mainnet and keep the device settings; anything else, or a mainnet still closed, is kept.
#[test]
fn saved_testnet_settings_move_to_an_open_mainnet_only() {
    let mainnet = crate::AppConfig {
        network: "mainnet".into(),
        node: "https://node.example.invalid".into(),
        api: "https://api.example.invalid".into(),
        ..crate::AppConfig::default()
    };
    let mut old = crate::AppConfig::public_testnet();
    old.wallet_address = Some("tswnm1old".into());
    old.onboarded = true;
    old.theme = "parchment".into();
    let moved = old.clone().leave_closed_testnet(Some(mainnet.clone()));
    assert_eq!(moved, crate::AppConfig { theme: "parchment".into(), ..mainnet.clone() });
    assert_eq!(old.clone().leave_closed_testnet(None), old);
    let custom = crate::AppConfig { node: "http://127.0.0.1:1".into(), ..old };
    assert_eq!(custom.clone().leave_closed_testnet(Some(mainnet)), custom);
}

#[test]
fn the_public_testnet_preset_is_https_and_its_package_key_reads() {
    let c = crate::AppConfig::public_testnet();
    assert_eq!(c.network().unwrap(), Network::Testnet);
    assert!(c.node.starts_with("https://") && c.api.starts_with("https://"));
    assert!(crate::key_from_hex(crate::TESTNET_RELEASE_KEY).is_some());
    assert!(crate::key_from_hex("zz").is_none());
}

/// The public API is https. Without root certificates configured explicitly the HTTP client panics ("`WebPki` is disabled") on the
/// first https call, which the wallet overview and the send command would have hit on the testnet: it must fail as a network error.
#[test]
fn the_https_api_client_fails_with_an_error_not_a_panic() {
    let error = crate::chain::Api::new("https://127.0.0.1:9").tip().unwrap_err().to_string();
    assert!(error.contains("unreachable"), "{error}");
}

/// Hybrid is the default (ADR 0144, decision D4): one phrase gives the classical address as before and a hybrid address, the same
/// strings the TypeScript wallet derives.
#[test]
fn a_phrase_gives_the_classical_address_as_before_and_the_same_hybrid_address_as_the_typescript_wallet() {
    let phrase = format!("{}art", "abandon ".repeat(23));
    let secret = wallet::account_secret(&phrase, Network::Devnet, 0).unwrap();
    let (hybrid, classical) = crate::wallet_addresses(&secret, Network::Devnet).unwrap();
    assert_eq!(classical, "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn", "existing phrases keep their v0 address");
    // Pinned from packages/wallet (walletAccounts of the same phrase).
    assert_eq!(hybrid, "dswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvlujk06");
    // The key shared by the Rust and TypeScript hybrid vectors.
    assert_eq!(
        wallet::hybrid_address_of(&[7; 32], Network::Devnet).unwrap(),
        "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh"
    );
    assert_eq!(Address::decode(&hybrid, Network::Devnet).unwrap().0[0], 1);
    assert_eq!(Address::decode(&classical, Network::Devnet).unwrap().0[0], 0);
}

/// Splits the 5,439 bytes of an empty-memo hybrid transfer and checks the record the way a node does.
fn check_hybrid_record(raw: &[u8], id: &[u8; 32], sender: &str) {
    use swanomaly_primitives::transaction::{AuthKey, AuthSig};
    assert_eq!(raw.len(), 75 + 4 + 5360, "75 bytes of transaction, a one-signature list of 5,360 bytes");
    assert_eq!(
        &raw[4..25],
        Address::decode(sender, Network::Devnet).unwrap().as_bytes(),
        "the sender field is the hybrid address"
    );
    assert_eq!(raw[4], 0x01);
    assert_eq!(
        (raw[75..79].to_vec(), raw[79], raw[80]),
        (vec![1, 0, 0, 0], 0, 1),
        "one signature, key index 0, AuthKey::Hybrid"
    );
    let ed_key: [u8; 32] = raw[81..113].try_into().unwrap();
    let ml_key: [u8; 1952] = raw[113..2065].try_into().unwrap();
    assert_eq!(raw[2065], 1, "AuthSig::Hybrid");
    let ed_sig: [u8; 64] = raw[2066..2130].try_into().unwrap();
    let ml_sig: [u8; 3309] = raw[2130..].try_into().unwrap();
    let key = AuthKey::Hybrid { ed25519: ed_key, ml_dsa_65: Box::new(ml_key) };
    let sig = AuthSig::Hybrid { ed25519: ed_sig, ml_dsa_65: Box::new(ml_sig) };
    swanomaly_crypto::auth::verify(&key, id, &sig).expect("both halves verify over the transaction id");
    assert_eq!(
        Address::from_auth_key(&key).encode(Network::Devnet).unwrap(),
        sender,
        "the key in the record hashes to the sender"
    );
    let mut bad = ml_sig;
    bad[100] ^= 1;
    let sig = AuthSig::Hybrid { ed25519: ed_sig, ml_dsa_65: Box::new(bad) };
    assert!(swanomaly_crypto::auth::verify(&key, id, &sig).is_err(), "the ML-DSA half is required");
}

#[test]
fn a_payment_from_the_hybrid_account_carries_both_signatures_and_the_consensus_minimum_fee() {
    let secret = [7u8; 32];
    let hybrid = wallet::hybrid_of(&secret);
    let sender = wallet::hybrid_address_of(&secret, Network::Devnet).unwrap();
    let to = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
    let (raw, id, fee) = wallet::signed_transfer_hybrid(&hybrid, Network::Devnet, 5, to, 1_000, b"").unwrap();
    check_hybrid_record(&raw, &id, &sender);
    assert_eq!(fee, swanomaly_consensus::rules::minimum_fee(raw.len()));
    assert_eq!(fee, u64::try_from(raw.len()).unwrap() * 10);
    // With a memo, as in the shared vector: 5,441 bytes.
    let (raw, _, fee) = wallet::signed_transfer_hybrid(&hybrid, Network::Devnet, 5, to, 123_456_789, b"hi").unwrap();
    assert_eq!((raw.len(), fee), (5_441, 54_410));
    assert!(
        wallet::signed_transfer_hybrid(&hybrid, Network::Testnet, 5, to, 1, b"").is_err(),
        "devnet address on testnet"
    );
}

#[test]
fn the_payment_cost_comes_from_the_fee_rule() {
    let h = wallet::payment_cost(wallet::AccountKind::Hybrid).unwrap();
    let c = wallet::payment_cost(wallet::AccountKind::Classical).unwrap();
    assert_eq!((h.bytes, h.fee), (5_439, 54_390), "about 5.4 KB, 0.0005439 SWNM");
    assert_eq!((c.bytes, c.fee), (178, 1_780));
    assert_eq!(h.fee, swanomaly_consensus::rules::minimum_fee(h.bytes));
}

/// A local HTTP server that plays the public API: fixed answers per path, and it records what is broadcast.
struct MockApi {
    base: String,
    posted: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

fn mock_api(routes: Vec<(String, serde_json::Value)>, broadcast_id: String) -> MockApi {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let posted = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&posted);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let (method, path) = {
                let mut p = line.split_whitespace();
                (p.next().unwrap_or("").to_owned(), p.next().unwrap_or("").to_owned())
            };
            let mut length = 0usize;
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            let (status, answer) = if method == "POST" {
                log.lock().unwrap().push(String::from_utf8(body).unwrap());
                ("200 OK", json!({ "id": broadcast_id }))
            } else {
                match routes.iter().find(|(p, _)| *p == path) {
                    Some((_, v)) => ("200 OK", v.clone()),
                    None => ("404 Not Found", json!({ "error": format!("no route {path}") })),
                }
            };
            let text = answer.to_string();
            let mut out = stream;
            write!(
                out,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
    });
    MockApi { base, posted }
}

fn account_json(address: &str, balance: u64, nonce: u64, multisig: bool) -> serde_json::Value {
    json!({ "address": address, "balance": balance, "spendable": balance, "nonce": nonce, "multisig": multisig })
}

/// An app on a devnet whose API is the mock, with a wallet from the all-"abandon" phrase, plus that wallet's two addresses.
async fn app_with_wallet(
    name: &str,
    routes: impl FnOnce(&str, &str) -> Vec<(String, serde_json::Value)>,
    broadcast_id: [u8; 32],
) -> (App, MockApi, String, String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("swanomaly-{name}-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let phrase = format!("{}art", "abandon ".repeat(23));
    let secret = wallet::account_secret(&phrase, Network::Devnet, 0).unwrap();
    let (hybrid, classical) = crate::wallet_addresses(&secret, Network::Devnet).unwrap();
    let api = mock_api(routes(&hybrid, &classical), hex::encode(broadcast_id));
    let mut config = app.config();
    config.api = api.base.clone();
    app.dispatch("config_save", serde_json::to_value(&config).unwrap()).await.unwrap();
    app.dispatch("wallet_store", json!({ "phrase": phrase, "password": "correct horse battery" })).await.unwrap();
    (app, api, hybrid, classical, dir)
}

/// Settings lost (reinstall that deletes them, damaged file, new identifier) while the keychain keeps the phrase: the address is
/// unknown until the wallet is unlocked, which gives the same one back. Setup relies on this (apps/desktop, walletPanel).
#[tokio::test]
async fn lost_settings_are_rebuilt_by_unlocking_the_stored_wallet() {
    let (app, _api, hybrid, classical, dir) = app_with_wallet("lost-settings", |_, _| Vec::new(), [0; 32]).await;
    drop(app);
    std::fs::remove_file(dir.join("config.json")).unwrap();
    let again = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let state = again.dispatch("state", json!(null)).await.unwrap();
    assert_eq!(state["wallet"]["exists"], true);
    assert_eq!(state["wallet"]["address"], serde_json::Value::Null);
    let state = again.dispatch("wallet_unlock", json!({ "password": "correct horse battery" })).await.unwrap();
    assert_eq!(state["wallet"]["address"], hybrid.as_str());
    assert_eq!(state["wallet"]["classical_address"], classical.as_str());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_new_wallet_stores_the_hybrid_address_as_primary_and_mines_to_it() {
    let (app, _api, hybrid, classical, dir) = app_with_wallet("hybrid-first", |_, _| Vec::new(), [0; 32]).await;
    let state = app.dispatch("state", json!(null)).await.unwrap();
    assert_eq!(state["wallet"]["address"], hybrid.as_str());
    assert_eq!(state["wallet"]["classical_address"], classical.as_str());
    assert!(hybrid.starts_with("dswnm1") && classical.starts_with("dswnm1"));
    let c = app.config();
    // The miner pays the payout address, else the wallet address: the hybrid one.
    assert_eq!(c.payout_address.or(c.wallet_address).unwrap(), hybrid);
    let costs = app.dispatch("wallet_cost", json!(null)).await.unwrap();
    assert_eq!(costs["hybrid"], json!({ "bytes": 5_439, "fee": 54_390 }));
    assert_eq!(costs["classical"], json!({ "bytes": 178, "fee": 1_780 }));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_wallet_saved_with_a_classical_address_moves_to_the_hybrid_one_on_unlock_and_keeps_its_funds_visible() {
    let (app, _api, hybrid, classical, dir) = app_with_wallet(
        "migrate",
        |h, c| {
            vec![
                (format!("/v1/address/{h}"), account_json(h, 0, 0, false)),
                (format!("/v1/address/{h}/txs?limit=50"), json!([])),
                (format!("/v1/address/{c}"), account_json(c, 700_000_000, 3, false)),
                (format!("/v1/address/{c}/txs?limit=50"), json!([])),
            ]
        },
        [0; 32],
    )
    .await;
    // Rewind the saved settings to what a wallet created before the hybrid default holds.
    let mut config = app.config();
    config.wallet_address = Some(classical.clone());
    config.classical_address = None;
    app.save_config(config).unwrap();
    app.dispatch("wallet_lock", json!(null)).await.unwrap();
    // Locked: the classical address is still the wallet's address and its balance is shown, not hidden.
    let overview = app.dispatch("wallet_overview", json!(null)).await.unwrap();
    assert_eq!(overview["account"]["balance"], 700_000_000);
    assert_eq!(overview["classical"], json!(null));
    let state = app.dispatch("wallet_unlock", json!({ "password": "correct horse battery" })).await.unwrap();
    assert_eq!(state["wallet"]["address"], hybrid.as_str());
    assert_eq!(state["wallet"]["classical_address"], classical.as_str());
    let overview = app.dispatch("wallet_overview", json!(null)).await.unwrap();
    assert_eq!(overview["account"]["balance"], 0, "the hybrid account");
    assert_eq!(overview["classical"]["address"], classical.as_str());
    assert_eq!(overview["classical"]["account"]["balance"], 700_000_000, "funds on the v0 address stay visible");
    assert_eq!(app.config().payout_address, None);
    // Unlocking again changes nothing.
    app.dispatch("wallet_lock", json!(null)).await.unwrap();
    let again = app.dispatch("wallet_unlock", json!({ "password": "correct horse battery" })).await.unwrap();
    assert_eq!(again["wallet"]["address"], hybrid.as_str());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_legacy_wallet_that_is_still_locked_shows_its_classical_balance() {
    let (app, _api, hybrid, classical, dir) = app_with_wallet(
        "legacy-locked",
        |_, c| {
            vec![
                (format!("/v1/address/{c}"), account_json(c, 42, 1, false)),
                (format!("/v1/address/{c}/txs?limit=50"), json!([])),
            ]
        },
        [0; 32],
    )
    .await;
    let _ = hybrid;
    let mut config = app.config();
    config.wallet_address = Some(classical.clone());
    config.classical_address = None;
    app.save_config(config).unwrap();
    app.dispatch("wallet_lock", json!(null)).await.unwrap();
    let overview = app.dispatch("wallet_overview", json!(null)).await.unwrap();
    assert_eq!(overview["account"]["balance"], 42);
    assert_eq!(overview["classical"], json!(null), "one account only, no double count");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn sending_from_the_hybrid_account_by_default_and_from_the_classical_one_on_request() {
    let phrase = format!("{}art", "abandon ".repeat(23));
    let secret = wallet::account_secret(&phrase, Network::Devnet, 0).unwrap();
    let to = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
    // The transaction ids the mock must answer: they depend on the unsigned transaction only.
    let (_, hybrid_id, _) =
        wallet::signed_transfer_hybrid(&wallet::hybrid_of(&secret), Network::Devnet, 2, to, 1_000, b"").unwrap();
    let (app, api, hybrid, classical, dir) = app_with_wallet(
        "send",
        |h, c| {
            vec![
                (format!("/v1/address/{h}"), account_json(h, 500_000_000, 2, false)),
                (format!("/v1/address/{c}"), account_json(c, 600_000_000, 4, false)),
                (format!("/v1/address/{c}/txs?limit=50"), json!([])),
            ]
        },
        hybrid_id,
    )
    .await;
    // Quote from the default (hybrid) account: the real fee of a signed hybrid payment is returned before sending.
    let quote = app.dispatch("wallet_quote", json!({ "to": to, "amount": "1000" })).await.unwrap();
    assert_eq!(quote["fee"], "54390");
    assert_eq!(quote["bytes"], 5_439);
    let sent = app.dispatch("wallet_send", json!({ "to": to, "amount": "1000" })).await.unwrap();
    assert_eq!(sent["id"], hex::encode(hybrid_id));
    let raw = hex::decode(
        serde_json::from_str::<serde_json::Value>(&api.posted.lock().unwrap()[0]).unwrap()["raw"].as_str().unwrap(),
    )
    .unwrap();
    check_hybrid_record(&raw, &hybrid_id, &hybrid);
    // The classical account pays the small Ed25519 fee from its own address.
    let quote = app.dispatch("wallet_quote", json!({ "to": to, "amount": "1000", "from": "classical" })).await.unwrap();
    assert_eq!((quote["fee"].as_str().unwrap(), quote["bytes"].as_u64().unwrap()), ("1780", 178));
    // Too much is refused with the fee counted.
    let too_much = app.dispatch("wallet_quote", json!({ "to": to, "amount": "500000000" })).await.unwrap_err();
    assert!(too_much.contains("exceed the spendable balance"), "{too_much}");
    assert!(app.dispatch("wallet_quote", json!({ "to": to, "amount": "1000", "from": "other" })).await.is_err());
    let _ = classical;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_classical_account_follows_its_conversion_phase_and_moves_everything_to_the_hybrid_one() {
    let phrase = format!("{}art", "abandon ".repeat(23));
    let secret = wallet::account_secret(&phrase, Network::Devnet, 0).unwrap();
    let (hybrid_address, _) = crate::wallet_addresses(&secret, Network::Devnet).unwrap();
    let (app, api, _hybrid, classical, dir) = app_with_wallet(
        "sweep",
        |h, c| {
            vec![
                (format!("/v1/address/{h}"), account_json(h, 0, 0, false)),
                (format!("/v1/address/{c}"), account_json(c, 1_000_000, 4, false)),
                (format!("/v1/address/{c}/txs?limit=50"), json!([])),
            ]
        },
        [9; 32],
    )
    .await;
    // The sweep quote: the whole spendable balance minus the real fee of an Ed25519 payment (1,780 cygnets).
    let quote = app.dispatch("wallet_sweep_quote", json!(null)).await.unwrap();
    assert_eq!(quote["fee"], "1780");
    assert_eq!(quote["amount"], (1_000_000 - 1_780).to_string());
    assert_eq!(quote["total"], "1000000");
    // The real send builds the same transaction to the hybrid address; the mock's id differs, which the wallet refuses.
    let key = KeyPair::from_secret(&secret);
    let (_, id, _) =
        wallet::signed_transfer(&key, Network::Devnet, 4, &hybrid_address, 1_000_000 - 1_780, b"").unwrap();
    let again = app.dispatch("wallet_sweep", json!(null)).await.unwrap_err();
    assert!(again.contains("another transaction id"), "{again}");
    let posted = api.posted.lock().unwrap().clone();
    assert_eq!(posted.len(), 1);
    let raw =
        hex::decode(serde_json::from_str::<serde_json::Value>(&posted[0]).unwrap()["raw"].as_str().unwrap()).unwrap();
    assert_eq!(raw.len(), 178);
    assert_eq!(
        &raw[4..25],
        Address::decode(&classical, Network::Devnet).unwrap().as_bytes(),
        "sent from the classical account"
    );
    assert_eq!(
        &raw[4 + 21 + 8 + 8 + 1..4 + 21 + 8 + 8 + 1 + 21],
        Address::decode(&hybrid_address, Network::Devnet).unwrap().as_bytes(),
        "to the hybrid account"
    );
    assert_ne!(id, [9; 32]);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_half_converted_classical_account_cannot_send_but_the_hybrid_account_can() {
    let to = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";
    let (app, _api, _hybrid, classical, dir) = app_with_wallet(
        "created",
        |h, c| {
            vec![
                (format!("/v1/address/{h}"), account_json(h, 9_000_000, 0, false)),
                (format!("/v1/address/{c}"), account_json(c, 9_000_000, 2, true)),
                (
                    format!("/v1/address/{c}/txs?limit=50"),
                    json!([{ "id": "aa", "height": 1, "sender": c, "nonce": 1, "fee": 1, "kind": "multisig_create", "recipient": null, "amount": null }]),
                ),
            ]
        },
        [0; 32],
    )
    .await;
    let refused =
        app.dispatch("wallet_quote", json!({ "to": to, "amount": "1000", "from": "classical" })).await.unwrap_err();
    assert!(refused.contains("half done"), "{refused}");
    assert!(
        app.dispatch("wallet_quote", json!({ "to": to, "amount": "1000" })).await.is_ok(),
        "the hybrid account is not affected"
    );
    let _ = classical;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_payout_address_accepts_both_address_versions() {
    let dir = std::env::temp_dir().join(format!("swanomaly-payout-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    for address in ["dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh", "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn"]
    {
        let state = app.dispatch("wallet_payout_only", json!({ "address": address })).await.unwrap();
        assert_eq!(state["wallet"]["payout_only"], address);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn pool_mode_is_a_setting_with_a_checked_address() {
    let dir = std::env::temp_dir().join(format!("swanomaly-pool-setting-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let state = app.dispatch("state", json!(null)).await.unwrap();
    assert_eq!(state["config"]["pool"], json!(null), "solo by default");
    let mut config = state["config"].clone();
    // A devnet pool address is kept (trimmed); a testnet address is refused on devnet.
    config["pool"] = json!("  dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn ");
    let saved = app.dispatch("config_save", config.clone()).await.unwrap();
    assert_eq!(saved["config"]["pool"], "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
    config["pool"] = json!("tswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qazj3rd");
    let refused = app.dispatch("config_save", config.clone()).await.unwrap_err();
    assert!(refused.contains("pool address"), "{refused}");
    assert_eq!(
        app.config().pool.as_deref(),
        Some("dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn"),
        "a refused save changes nothing"
    );
    // An empty pool address mines solo again.
    config["pool"] = json!("");
    let solo = app.dispatch("config_save", config).await.unwrap();
    assert_eq!(solo["config"]["pool"], json!(null));
    // A payout address can be set, and an empty one clears it.
    let paid = app
        .dispatch("wallet_payout_only", json!({ "address": "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn" }))
        .await
        .unwrap();
    assert_eq!(paid["wallet"]["payout_only"], "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
    let cleared = app.dispatch("wallet_payout_only", json!({ "address": "  " })).await.unwrap();
    assert_eq!(cleared["wallet"]["payout_only"], json!(null));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_ai_models_come_from_the_public_api_and_their_history_is_optional() {
    let dir = std::env::temp_dir().join(format!("swanomaly-ai-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let models = json!({
        "height": 1240, "training_start_height": 100, "window_blocks": 720, "first_scored_height": 720,
        "models": [{ "table_id": 1003, "code": "ATM-03", "version": 412, "task_version": 1, "k": 4, "h": 2,
                     "model_hash": "ab", "open_window": null, "last_frozen": null }],
    });
    // No history endpoint: the answer carries the models and a null history, not an error.
    let api = mock_api(vec![("/v1/ai".into(), models.clone())], String::new());
    let mut config = app.config();
    config.api = api.base.clone();
    app.dispatch("config_save", serde_json::to_value(&config).unwrap()).await.unwrap();
    let answer = app.dispatch("ai", json!(null)).await.unwrap();
    assert_eq!(answer["ai"]["models"][0]["version"], 412);
    assert!(answer["history"].is_null());
    // With a history endpoint, it is passed through as served.
    let history = json!({ "recorded_from_height": 10, "persisted": true, "window_blocks": 720, "models": [] });
    let api = mock_api(vec![("/v1/ai".into(), models), ("/v1/ai/history".into(), history.clone())], String::new());
    config.api = api.base.clone();
    app.dispatch("config_save", serde_json::to_value(&config).unwrap()).await.unwrap();
    assert_eq!(app.dispatch("ai", json!(null)).await.unwrap()["history"], history);
    // Without the models there is nothing to show: an error, which the screen turns into its own state.
    let none = mock_api(vec![], String::new());
    config.api = none.base.clone();
    app.dispatch("config_save", serde_json::to_value(&config).unwrap()).await.unwrap();
    assert!(app.dispatch("ai", json!(null)).await.is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn between_two_connections_the_miner_is_on_with_no_error_and_keeps_the_figures_of_the_run() {
    let status = swanomaly_miner::StatusCell::default();
    *status.lock().unwrap() = swanomaly_miner::MinerStatus {
        network: Some("devnet".into()),
        height: Some(120),
        table: Some((3011, 1)),
        mining_table: true,
        attempts: 5_000,
        shares: 7,
        blocks: 2,
        error: Some("transport error".into()),
        ..swanomaly_miner::MinerStatus::default()
    };
    crate::reconnecting(&status);
    let after = status.lock().unwrap().clone();
    assert!(after.running, "the app keeps trying: the screens offer to stop, not to start");
    let kept = swanomaly_miner::MinerStatus {
        attempts: 5_000,
        shares: 7,
        blocks: 2,
        ..swanomaly_miner::MinerStatus::default()
    };
    assert_eq!(after, swanomaly_miner::MinerStatus { running: true, ..kept });
}

#[tokio::test]
async fn scientific_computing_is_off_until_asked_and_leaves_the_miner_as_it_was() {
    let dir = std::env::temp_dir().join(format!("swanomaly-science-off-{}", std::process::id()));
    let app = App::new(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default());
    let view = app.dispatch("science_state", serde_json::Value::Null).await.unwrap();
    assert_eq!((view["settings"]["enabled"].as_bool(), view["status"]["state"].as_str()), (Some(false), Some("off")));
    // Turning it on without the consent is refused and writes nothing.
    let mut wanted = view["settings"].clone();
    wanted["enabled"] = json!(true);
    assert!(app.dispatch("science_save", wanted).await.is_err());
    assert!(!dir.join("science.json").exists() && !dir.join("science-identity.json").exists());
    assert_eq!(app.dispatch("miner_status", serde_json::Value::Null).await.unwrap()["running"].as_bool(), Some(false));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_mining_uses_is_told_to_science() {
    use crate::DeviceSettings;
    use crate::science::MiningUse;
    let both = DeviceSettings { cpu_enabled: true, gpu_enabled: true, ..DeviceSettings::default() };
    let card = DeviceSettings { cpu_enabled: false, gpu_enabled: true, ..DeviceSettings::default() };
    assert_eq!(MiningUse::of(&both, 6).used(), (6, true));
    assert_eq!(MiningUse::of(&card, 6).used(), (1, true));
}

/// The choice of devices is saved, and settings saved by an earlier version keep their meaning.
#[test]
fn the_device_choice_gives_the_cards_and_the_threads() {
    use crate::{DeviceSettings, PowerProfile};
    let old: DeviceSettings = serde_json::from_str(r#"{"cpu_enabled":true,"gpu_enabled":true}"#).unwrap();
    assert_eq!((old.simultaneous, old.gpus_off, old.cpu_threads), (false, 0, 0));
    assert_eq!(old.cards(3), [0, 1, 2]);
    assert_eq!(old.cards(0), [0], "none found: the engine says why card 0 cannot be used");
    assert_eq!(old.threads(PowerProfile::Balanced, 16), 8);
    let chosen = DeviceSettings { gpus_off: 0b010, cpu_threads: 6, simultaneous: true, ..old };
    assert_eq!(chosen.cards(3), [0, 2]);
    assert_eq!(chosen.threads(PowerProfile::Max, 16), 6);
    assert_eq!(chosen.threads(PowerProfile::Max, 4), 4, "never more than the cores");
    assert_eq!(DeviceSettings { gpu_enabled: false, ..chosen }.cards(3), [] as [u32; 0]);
    let saved: DeviceSettings = serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
    assert_eq!(saved, chosen);
}
