//! File KEKs everywhere; PKCS#11 KEKs on `SoftHSM` when the dev image provides it.

use std::path::PathBuf;
use std::sync::Mutex;

use cryptoki::object::{Attribute, AttributeType};

use super::*;

fn scratch(name: &str) -> PathBuf {
    let mut suffix = [0u8; 8];
    rand::RngExt::fill(&mut rand::rng(), &mut suffix);
    let dir = std::env::temp_dir().join(format!("swanomaly-keystore-{name}-{}", hex::encode(suffix)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn file_kek_seals_for_one_purpose() {
    let dir = scratch("file");
    let kek = FileKek::generate(&dir.join("a.kek")).unwrap();
    assert!(FileKek::generate(&dir.join("a.kek")).is_err(), "never overwrites a key");
    let other = FileKek::generate(&dir.join("b.kek")).unwrap();
    let sealed = kek.seal("member-key", b"shares").unwrap();
    assert!(is_sealed(&sealed));
    assert_eq!(kek.open("member-key", &sealed).unwrap().as_slice(), b"shares");
    assert!(matches!(kek.open("gateway-key", &sealed), Err(KeystoreError::Open)));
    assert!(matches!(other.open("member-key", &sealed), Err(KeystoreError::Open)));
    let mut tampered = sealed.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(kek.open("member-key", &tampered).is_err());
    // Reloaded from its file, the KEK opens what it sealed.
    let again = FileKek::load(&dir.join("a.kek")).unwrap();
    assert_eq!(again.open("member-key", &sealed).unwrap().as_slice(), b"shares");
    // Two seals of the same bytes differ (fresh nonce).
    assert_ne!(kek.seal("member-key", b"shares").unwrap(), sealed);
}

#[test]
fn secret_files_refuse_mixing_sealed_and_plain() {
    let dir = scratch("mix");
    let kek = FileKek::generate(&dir.join("k")).unwrap();
    write_secret(&dir.join("sealed"), Some(&kek), "member-key", b"abc").unwrap();
    write_secret(&dir.join("plain"), None, "member-key", b"abc").unwrap();
    assert_eq!(read_secret(&dir.join("sealed"), Some(&kek), "member-key").unwrap().as_slice(), b"abc");
    assert_eq!(read_secret(&dir.join("plain"), None, "member-key").unwrap().as_slice(), b"abc");
    assert!(matches!(read_secret(&dir.join("plain"), Some(&kek), "member-key"), Err(KeystoreError::Format(_))));
    assert!(matches!(read_secret(&dir.join("sealed"), None, "member-key"), Err(KeystoreError::Format(_))));
}

#[test]
fn specifications_parse() {
    assert_eq!("file:/k/a.kek".parse::<KekSpec>().unwrap(), KekSpec::File(PathBuf::from("/k/a.kek")));
    let spec: KekSpec = "pkcs11:module=/lib/p11.so;token=member-3;key=swanomaly-kek;pin-file=/k/pin".parse().unwrap();
    assert_eq!(
        spec,
        KekSpec::Pkcs11(Pkcs11Spec {
            module: PathBuf::from("/lib/p11.so"),
            token: "member-3".into(),
            key: "swanomaly-kek".into(),
            pin_file: PathBuf::from("/k/pin"),
        })
    );
    assert!("pkcs11:module=/x;token=t;pin-file=/p".parse::<KekSpec>().is_err(), "key= is required");
    assert!("pkcs11:module=/x;token=t;key=k;pin-file=/p;colour=red".parse::<KekSpec>().is_err());
    assert!("vault:abc".parse::<KekSpec>().is_err());
}

/// Token creation picks the free slot: one test at a time.
static TOKENS: Mutex<()> = Mutex::new(());

fn softhsm() -> Option<PathBuf> {
    let module = PathBuf::from(std::env::var(MODULE_ENV).ok()?);
    module.exists().then_some(module)
}

fn token(module: &Path, dir: &Path, name: &str) -> Pkcs11Spec {
    let _guard = TOKENS.lock().unwrap();
    let mut suffix = [0u8; 4];
    rand::RngExt::fill(&mut rand::rng(), &mut suffix);
    let label = format!("{name}-{}", hex::encode(suffix));
    init_token(module, &label, "so-pin-1", "user-pin-1").unwrap();
    let pin_file = dir.join(format!("{label}.pin"));
    std::fs::write(&pin_file, "user-pin-1\n").unwrap();
    Pkcs11Spec { module: module.to_path_buf(), token: label, key: "swanomaly-kek".into(), pin_file }
}

#[test]
fn pkcs11_kek_on_softhsm() {
    let Some(module) = softhsm() else {
        eprintln!("skipped: {MODULE_ENV} does not name a PKCS#11 module (the dev image sets it)");
        return;
    };
    let dir = scratch("p11");
    let spec = token(&module, &dir, "member-3");
    let kek = Pkcs11Kek::generate(spec.clone()).unwrap();
    assert!(Pkcs11Kek::generate(spec.clone()).is_err(), "one key per label");
    let sealed = kek.seal("member-key", b"bls, ecdh and ml-kem shares").unwrap();
    assert_eq!(kek.open("member-key", &sealed).unwrap().as_slice(), b"bls, ecdh and ml-kem shares");
    assert!(matches!(kek.open("company-key", &sealed), Err(KeystoreError::Open)));
    let mut tampered = sealed.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(kek.open("member-key", &tampered).is_err());

    // The key is found again by its specification, also through the generic opener.
    let spec_text = format!(
        "pkcs11:module={};token={};key=swanomaly-kek;pin-file={}",
        module.display(),
        spec.token,
        spec.pin_file.display()
    );
    let reopened = spec_text.parse::<KekSpec>().unwrap().open().unwrap();
    assert_eq!(reopened.open("member-key", &sealed).unwrap().as_slice(), b"bls, ecdh and ml-kem shares");

    // Another member's HSM key does not open it, even under the same key label.
    let other = Pkcs11Kek::generate(token(&module, &dir, "member-4")).unwrap();
    assert!(other.open("member-key", &sealed).is_err());

    // The key never leaves the token: its value cannot be read.
    kek.with_session(|s| {
        let attrs = s.get_attributes(kek.key, &[AttributeType::Extractable, AttributeType::Sensitive]).map_err(p11)?;
        assert!(attrs.contains(&Attribute::Extractable(false)) && attrs.contains(&Attribute::Sensitive(true)));
        assert!(s.get_attributes(kek.key, &[AttributeType::Value]).map_or(true, |v| v.is_empty()));
        Ok(())
    })
    .unwrap();

    // A wrong PIN is refused. (Within one process a token stays logged in while any session is
    // open, so this uses a token whose sessions are all closed.)
    let fresh = token(&module, &dir, "member-5");
    drop(Pkcs11Kek::generate(fresh.clone()).unwrap());
    let bad_pin = dir.join("bad.pin");
    std::fs::write(&bad_pin, "wrong").unwrap();
    let err = Pkcs11Kek::load(Pkcs11Spec { pin_file: bad_pin, ..fresh.clone() }).err().expect("wrong PIN accepted");
    assert!(err.to_string().contains("Login"), "{err}");
    assert!(Pkcs11Kek::load(fresh).is_ok());
    drop(spec);
}
