//! # swanomaly-pkg
//!
//! Table packages (§9.12, Appendix B.8): a canonical tar archive compressed with zstd that
//! holds `manifest.public.toml`, the engine libraries under `engines/`, optionally
//! `zk/guest.elf`, `BLAKE3SUMS` and `signatures/` (the Swanomaly release-key signature and, from CI,
//! the cosign bundle). `package_hash` is the BLAKE3 hash of the archive bytes and is recorded in
//! the on-chain registry (§6.16); `manifest_hash` is the BLAKE3 hash of `manifest.public.toml`
//! (ADR 0021).
//!
//! A package is accepted only if its hash is the registry's, every file listed in `BLAKE3SUMS`
//! matches, no other file is present, the release key signed `BLAKE3SUMS`, and the manifest
//! names the expected table version.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::Read;

use swanomaly_crypto::ed25519::{KeyPair, verify_strict};
use swanomaly_primitives::hash::{Hash, tagged_hash};

/// `manifest.public.toml`.
pub const MANIFEST: &str = "manifest.public.toml";
/// `BLAKE3SUMS`.
pub const SUMS: &str = "BLAKE3SUMS";
/// Release-key signature over `BLAKE3SUMS` (hex).
pub const RELEASE_SIGNATURE: &str = "signatures/swanomaly-release.sig";
/// Cosign bundle produced by CI.
pub const COSIGN_BUNDLE: &str = "signatures/cosign.bundle";
/// zk guest image.
pub const ZK_GUEST: &str = "zk/guest.elf";
/// Tag of the message the release key signs.
pub const SUMS_TAG: &str = "swanomaly/v1/package-sums";
/// Largest decompressed package.
pub const MAX_UNPACKED: u64 = 512 << 20;
/// zstd level of canonical archives.
const ZSTD_LEVEL: i32 = 19;

/// Package failures.
#[derive(Debug, thiserror::Error)]
pub enum PkgError {
    /// The archive does not hash to the registry's `package_hash`.
    #[error("package hash {0} does not match the registry")]
    HashMismatch(String),
    /// The archive is not a canonical package.
    #[error("malformed package: {0}")]
    Malformed(String),
    /// A file differs from `BLAKE3SUMS`, or a file is missing or unlisted.
    #[error("file check failed: {0}")]
    Sums(String),
    /// The release signature does not verify.
    #[error("release signature does not verify")]
    Signature,
    /// The manifest names another table version.
    #[error("package is for table {0} version {1}")]
    WrongTable(u32, u32),
    /// The manifest does not parse.
    #[error("manifest: {0}")]
    Manifest(String),
    /// I/O failure.
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
}

fn malformed(why: impl Into<String>) -> PkgError {
    PkgError::Malformed(why.into())
}

/// The public part of a table manifest (B.7 `[table]` and `[public]`).
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct PublicManifest {
    /// `[table]`.
    pub table: TableSection,
    /// `[public]`.
    pub public: PublicSection,
}

/// `[table]`.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct TableSection {
    /// Table id.
    pub id: u32,
    /// Code, for example `ATM-11`.
    pub code: String,
    /// Version.
    pub version: u32,
    /// Family code.
    pub family: String,
    /// Sigil.
    pub sigil: u16,
    /// Cost class (`S`, `M`, `L`).
    pub cost_class: String,
    /// Safety class.
    pub safety_class: String,
}

/// `[public]`.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublicSection {
    /// Public name.
    pub name: String,
    /// Validation modes (`CA`, `ZK`).
    pub validation: Vec<String>,
    /// Base weight.
    pub base_weight: u32,
    /// α.
    pub alpha: toml::Value,
    /// `cal_min` in bits.
    pub cal_min_bits: toml::Value,
    /// `cal_max` in bits.
    pub cal_max_bits: toml::Value,
}

/// `manifest.public.toml` from the restricted `manifest.toml`: only `[table]` and `[public]`
/// leave the tables repository (B.7).
pub fn public_manifest(full: &str) -> Result<String, PkgError> {
    #[derive(serde::Deserialize)]
    struct Full {
        table: TableSection,
        public: PublicSection,
    }
    let parsed: Full = toml::from_str(full).map_err(|e| PkgError::Manifest(e.to_string()))?;
    toml::to_string(&PublicManifest { table: parsed.table, public: parsed.public })
        .map_err(|e| PkgError::Manifest(e.to_string()))
}

/// `package_hash` (B.8): BLAKE3 of the archive bytes.
#[must_use]
pub fn package_hash(archive: &[u8]) -> Hash {
    *blake3::hash(archive).as_bytes()
}

/// `manifest_hash`: BLAKE3 of `manifest.public.toml` (ADR 0021).
#[must_use]
pub fn manifest_hash(manifest_public: &str) -> Hash {
    *blake3::hash(manifest_public.as_bytes()).as_bytes()
}

/// The devnet release key, derived from the public devnet seed like the other devnet keys.
#[must_use]
pub fn devnet_release_key() -> KeyPair {
    KeyPair::from_secret(&tagged_hash("swanomaly/devnet/key", b"release\x00"))
}

/// What goes into a package.
#[derive(Debug, Clone, Default)]
pub struct PackageInput {
    /// `manifest.public.toml` text.
    pub manifest_public: String,
    /// Engine files by name (`linux-x86_64-avx2.so`, `cuda-sm90.cubin`, …).
    pub engines: BTreeMap<String, Vec<u8>>,
    /// zk guest image, once ZK is enabled (Q-07).
    pub zk_guest: Option<Vec<u8>>,
    /// Cosign bundle from CI.
    pub cosign_bundle: Option<Vec<u8>>,
}

fn sums_text(files: &BTreeMap<String, Vec<u8>>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (path, data) in files.iter().filter(|(p, _)| p.as_str() != SUMS && !p.starts_with("signatures/")) {
        let _ = writeln!(out, "{}  {path}", blake3::hash(data).to_hex());
    }
    out
}

fn valid_engine_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && !name.starts_with('.')
}

/// Builds the canonical archive, signed with the release key.
pub fn build(input: &PackageInput, release: &KeyPair) -> Result<Vec<u8>, PkgError> {
    toml::from_str::<PublicManifest>(&input.manifest_public).map_err(|e| PkgError::Manifest(e.to_string()))?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(MANIFEST.into(), input.manifest_public.clone().into_bytes());
    for (name, bytes) in &input.engines {
        if !valid_engine_name(name) {
            return Err(malformed(format!("engine name {name:?}")));
        }
        files.insert(format!("engines/{name}"), bytes.clone());
    }
    if let Some(guest) = &input.zk_guest {
        files.insert(ZK_GUEST.into(), guest.clone());
    }
    let sums = sums_text(&files);
    let signature = release.sign(&tagged_hash(SUMS_TAG, sums.as_bytes()));
    files.insert(SUMS.into(), sums.into_bytes());
    files.insert(RELEASE_SIGNATURE.into(), format!("{}\n", hex::encode(signature)).into_bytes());
    if let Some(bundle) = &input.cosign_bundle {
        files.insert(COSIGN_BUNDLE.into(), bundle.clone());
    }
    let mut tar = tar::Builder::new(Vec::new());
    tar.mode(tar::HeaderMode::Deterministic);
    for (path, data) in &files {
        let mut header = tar::Header::new_ustar();
        header.set_size(data.len() as u64);
        header.set_mode(if path.starts_with("engines/") { 0o755 } else { 0o644 });
        header.set_mtime(0);
        header.set_uid(0);
        header.set_gid(0);
        header.set_entry_type(tar::EntryType::Regular);
        tar.append_data(&mut header, path, data.as_slice())?;
    }
    let tar = tar.into_inner()?;
    Ok(zstd::stream::encode_all(tar.as_slice(), ZSTD_LEVEL)?)
}

/// A verified package.
#[derive(Debug, Clone)]
pub struct Package {
    /// The public manifest.
    pub manifest: PublicManifest,
    /// Every file by path.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    /// Engine file names in the package.
    pub fn engines(&self) -> impl Iterator<Item = &str> {
        self.files.keys().filter_map(|p| p.strip_prefix("engines/"))
    }

    /// The bytes of an engine file.
    #[must_use]
    pub fn engine(&self, name: &str) -> Option<&[u8]> {
        self.files.get(&format!("engines/{name}")).map(Vec::as_slice)
    }

    /// The best engine for this host among `candidates` (best first).
    #[must_use]
    pub fn best_engine<'a>(&self, candidates: &[&'a str]) -> Option<(&'a str, &[u8])> {
        candidates.iter().find_map(|c| self.engine(c).map(|b| (*c, b)))
    }
}

fn allowed_path(path: &str) -> bool {
    match path.split_once('/') {
        None => path == MANIFEST || path == SUMS,
        Some(("engines", name)) => valid_engine_name(name),
        Some(("zk", "guest.elf") | ("signatures", "swanomaly-release.sig" | "cosign.bundle")) => true,
        _ => false,
    }
}

/// Opens and verifies a package: hash (when the registry records one), canonical layout,
/// `BLAKE3SUMS`, release signature and table version.
pub fn open(
    archive: &[u8],
    expected_hash: Option<&Hash>,
    release_key: &[u8; 32],
    table: (u32, u32),
) -> Result<Package, PkgError> {
    let hash = package_hash(archive);
    if let Some(expected) = expected_hash
        && *expected != hash
    {
        return Err(PkgError::HashMismatch(hex::encode(hash)));
    }
    let package = open_any(archive, release_key)?;
    let m = &package.manifest.table;
    if (m.id, m.version) != table {
        return Err(PkgError::WrongTable(m.id, m.version));
    }
    Ok(package)
}

/// Verifies layout, `BLAKE3SUMS` and the release signature, for any table (genesis tooling,
/// which then records the package's hash for the table its manifest names).
pub fn open_any(archive: &[u8], release_key: &[u8; 32]) -> Result<Package, PkgError> {
    let mut tar_bytes = Vec::new();
    zstd::stream::Decoder::new(archive)?.take(MAX_UNPACKED + 1).read_to_end(&mut tar_bytes)?;
    if tar_bytes.len() as u64 > MAX_UNPACKED {
        return Err(malformed("larger than the unpacked limit"));
    }
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut previous: Option<String> = None;
    for entry in tar::Archive::new(tar_bytes.as_slice()).entries()? {
        let mut entry = entry?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            return Err(malformed("non-regular entry"));
        }
        let path = entry.path()?.to_str().ok_or_else(|| malformed("non-UTF-8 path"))?.to_owned();
        if !allowed_path(&path) {
            return Err(malformed(format!("unexpected path {path:?}")));
        }
        if previous.as_ref().is_some_and(|p| *p >= path) {
            return Err(malformed("entries not in canonical order or duplicated"));
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        previous = Some(path.clone());
        files.insert(path, data);
    }
    let sums = files.get(SUMS).ok_or_else(|| malformed("no BLAKE3SUMS"))?;
    let sums_str = std::str::from_utf8(sums).map_err(|_| malformed("BLAKE3SUMS is not UTF-8"))?;
    if sums_str != sums_text(&files) {
        return Err(PkgError::Sums("BLAKE3SUMS does not describe the files exactly".into()));
    }
    let sig_hex = files.get(RELEASE_SIGNATURE).ok_or_else(|| malformed("no release signature"))?;
    let signature: [u8; 64] = hex::decode(String::from_utf8_lossy(sig_hex).trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| malformed("bad release signature encoding"))?;
    verify_strict(release_key, &tagged_hash(SUMS_TAG, sums), &signature).map_err(|_| PkgError::Signature)?;
    let manifest_text = files.get(MANIFEST).ok_or_else(|| malformed("no manifest"))?;
    let manifest: PublicManifest =
        toml::from_str(&String::from_utf8_lossy(manifest_text)).map_err(|e| PkgError::Manifest(e.to_string()))?;
    Ok(Package { manifest, files })
}

impl Package {
    /// `manifest_hash` of this package's manifest.
    #[must_use]
    pub fn manifest_hash(&self) -> Hash {
        self.files.get(MANIFEST).map_or([0; 32], |m| *blake3::hash(m).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = include_str!("../../../tables/atm-11/v1/manifest.toml");

    type Entries = Vec<(String, Vec<u8>)>;

    fn input() -> PackageInput {
        let mut engines = BTreeMap::new();
        engines.insert("linux-x86_64.so".to_string(), vec![1, 2, 3]);
        engines.insert("linux-x86_64-avx2.so".to_string(), vec![4, 5]);
        PackageInput { manifest_public: public_manifest(FULL).unwrap(), engines, ..PackageInput::default() }
    }

    #[test]
    fn only_public_sections_leave_the_tables_repository() {
        let public = public_manifest(FULL).unwrap();
        assert!(public.contains("[table]") && public.contains("[public]"));
        for private in ["[private]", "[review]", "[budgets]", "[robustness]", "tdd", "calibration_hash"] {
            assert!(!public.contains(private), "{private} leaked");
        }
    }

    #[test]
    fn packages_are_canonical_signed_and_bound_to_their_hash() {
        let key = devnet_release_key();
        let a = build(&input(), &key).unwrap();
        assert_eq!(a, build(&input(), &key).unwrap(), "reproducible");
        let hash = package_hash(&a);
        let pkg = open(&a, Some(&hash), &key.public_key(), (1011, 1)).unwrap();
        assert_eq!(pkg.engines().collect::<Vec<_>>(), ["linux-x86_64-avx2.so", "linux-x86_64.so"]);
        assert_eq!(pkg.best_engine(&["linux-x86_64-avx512.so", "linux-x86_64-avx2.so"]).unwrap().1, [4, 5]);
        assert!(matches!(open(&a, Some(&[0; 32]), &key.public_key(), (1011, 1)), Err(PkgError::HashMismatch(_))));
        assert!(matches!(
            open(&a, None, &KeyPair::from_secret(&[9; 32]).public_key(), (1011, 1)),
            Err(PkgError::Signature)
        ));
        assert!(matches!(open(&a, None, &key.public_key(), (1011, 2)), Err(PkgError::WrongTable(1011, 1))));
    }

    #[test]
    fn tampered_or_extra_files_are_refused() {
        let key = devnet_release_key();
        let rebuild = |edit: &dyn Fn(&mut Entries)| {
            let tar_bytes = zstd::stream::decode_all(build(&input(), &key).unwrap().as_slice()).unwrap();
            let mut entries: Entries = tar::Archive::new(tar_bytes.as_slice())
                .entries()
                .unwrap()
                .map(|e| {
                    let mut e = e.unwrap();
                    let p = e.path().unwrap().to_str().unwrap().to_owned();
                    let mut d = Vec::new();
                    e.read_to_end(&mut d).unwrap();
                    (p, d)
                })
                .collect();
            edit(&mut entries);
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut b = tar::Builder::new(Vec::new());
            for (p, d) in &entries {
                let mut h = tar::Header::new_ustar();
                h.set_size(d.len() as u64);
                h.set_entry_type(tar::EntryType::Regular);
                b.append_data(&mut h, p, d.as_slice()).unwrap();
            }
            zstd::stream::encode_all(b.into_inner().unwrap().as_slice(), 3).unwrap()
        };
        let swapped =
            rebuild(&|e| e.iter_mut().filter(|(p, _)| p.starts_with("engines/")).for_each(|(_, d)| d[0] ^= 1));
        assert!(matches!(open(&swapped, None, &key.public_key(), (1011, 1)), Err(PkgError::Sums(_))));
        let extra = rebuild(&|e| e.push(("engines/zz-extra.so".into(), vec![0])));
        assert!(matches!(open(&extra, None, &key.public_key(), (1011, 1)), Err(PkgError::Sums(_))));
        let escape = rebuild(&|e| e.push(("aaa-unexpected".into(), vec![0])));
        assert!(matches!(open(&escape, None, &key.public_key(), (1011, 1)), Err(PkgError::Malformed(_))));
    }
}
