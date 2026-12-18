//! Table packages for the miner (§9.12, §12.3 step 1, §12.7, ADR 0021): find the package of the
//! drawn table, check it against the on-chain `package_hash` and the release key, and extract the
//! best engine for this host.
//!
//! Lookup order: the local cache, packages given on the command line, then each source (the
//! package CDN and its mirror, `https://…` or `file://…`) at `<source>/<package_hash>.aurpkg`.
//! On devnet, where genesis records no package hashes, a package given on the command line is
//! accepted for the table its manifest names once its release signature verifies.

use std::path::{Path, PathBuf};

use anyhow::Context;

use swanomaly_pkg::{Package, open, package_hash};
use swanomaly_primitives::Network;
use swanomaly_primitives::hash::Hash;

/// Largest package downloaded.
const MAX_DOWNLOAD: u64 = 600 << 20;

/// Where packages come from and who must have signed them.
pub struct Packages {
    cache: PathBuf,
    sources: Vec<String>,
    local: Vec<PathBuf>,
    release_key: Option<[u8; 32]>,
    network: Network,
}

impl Packages {
    /// Package settings; `release_key` defaults to the devnet key on devnet and is required on
    /// testnet and mainnet.
    pub fn new(
        cache: PathBuf,
        sources: Vec<String>,
        local: Vec<PathBuf>,
        release_key: Option<[u8; 32]>,
        network: Network,
    ) -> Packages {
        let release_key = release_key
            .or_else(|| (network == Network::Devnet).then(|| swanomaly_pkg::devnet_release_key().public_key()));
        Packages { cache, sources, local, release_key, network }
    }

    /// The verified package of `table`, if one can be found.
    pub fn resolve(&self, table: (u32, u32), registry_hash: Hash) -> anyhow::Result<Option<Package>> {
        let Some(key) = self.release_key else {
            tracing::warn!("no release key for this network: packages are not loaded (set [packages] release_key)");
            return Ok(None);
        };
        if registry_hash == [0; 32] {
            if self.network != Network::Devnet {
                return Ok(None);
            }
            for path in &self.local {
                let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
                if let Ok(pkg) = open(&bytes, None, &key, table) {
                    tracing::info!(path = %path.display(), "devnet: package from the command line (no hash in genesis)");
                    return Ok(Some(pkg));
                }
            }
            return Ok(None);
        }
        let name = format!("{}.aurpkg", hex::encode(registry_hash));
        let cached = self.cache.join(&name);
        if let Ok(bytes) = std::fs::read(&cached) {
            tracing::debug!(table = table.0, "package found in the cache");
            return Ok(Some(open(&bytes, Some(&registry_hash), &key, table)?));
        }
        let mut candidates: Vec<(String, anyhow::Result<Vec<u8>>)> = Vec::new();
        for path in &self.local {
            candidates.push((path.display().to_string(), std::fs::read(path).map_err(anyhow::Error::from)));
        }
        for source in &self.sources {
            let url = format!("{}/{name}", source.trim_end_matches('/'));
            tracing::info!(table = table.0, %url, "package not in the cache: downloading it");
            let started = std::time::Instant::now();
            let bytes = fetch(&url);
            if let Ok(b) = &bytes {
                tracing::info!(
                    table = table.0,
                    bytes = b.len(),
                    seconds = started.elapsed().as_secs(),
                    "package downloaded"
                );
            }
            candidates.push((url, bytes));
        }
        for (origin, bytes) in candidates {
            let bytes = match bytes {
                Ok(bytes) => bytes,
                Err(e) => {
                    if origin.contains("://") {
                        tracing::warn!(table = table.0, %origin, error = %e, "cannot download the package from this source; trying the next one");
                    } else {
                        tracing::debug!(%origin, error = %e, "package not available from this source");
                    }
                    continue;
                }
            };
            if package_hash(&bytes) != registry_hash {
                continue;
            }
            match open(&bytes, Some(&registry_hash), &key, table) {
                Ok(pkg) => {
                    std::fs::create_dir_all(&self.cache)?;
                    let tmp = cached.with_extension("tmp");
                    std::fs::write(&tmp, &bytes)?;
                    std::fs::rename(&tmp, &cached)?;
                    tracing::info!(%origin, table = table.0, "package verified and cached");
                    return Ok(Some(pkg));
                }
                Err(e) => tracing::warn!(%origin, error = %e, "package refused"),
            }
        }
        Ok(None)
    }

    /// Writes the best engine of `package` for this host into the cache and returns its path: the CPU engine, or with `gpu` the CUDA engine.
    pub fn engine_file(&self, package: &Package, gpu: bool) -> anyhow::Result<Option<(String, PathBuf)>> {
        let candidates = if gpu {
            engine_abi::gpu_candidates()
        } else {
            engine_abi::host_candidates(host_has("avx512f"), host_has("avx2"))
        };
        let Some((name, bytes)) = package.best_engine(candidates) else { return Ok(None) };
        let dir = self.cache.join("engines");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!(
            "{}-{}-{}",
            package.manifest.table.id,
            hex::encode(&blake3::hash(bytes).as_bytes()[..8]),
            name
        ));
        if !path.exists() {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, bytes)?;
            make_executable(&tmp)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(Some((name.to_string(), path)))
    }
}

/// The path of a `file://` URL (the part after the scheme): percent-escapes are decoded and, on Windows, `/C:/dir` becomes `C:/dir`.
fn file_url_path(rest: &str) -> PathBuf {
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped =
            (bytes[i] == b'%').then(|| rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        if let Some(b) = escaped {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8_lossy(&out).into_owned();
    let drive = text.as_bytes();
    if drive.len() >= 3 && drive[0] == b'/' && drive[1].is_ascii_alphabetic() && drive[2] == b':' {
        return PathBuf::from(&text[1..]);
    }
    PathBuf::from(text)
}

fn fetch(url: &str) -> anyhow::Result<Vec<u8>> {
    if let Some(rest) = url.strip_prefix("file://") {
        return Ok(std::fs::read(file_url_path(rest))?);
    }
    // Server certificates are checked against the operating system's trust store (no bundled
    // root data, §22.3).
    let roots: Vec<ureq::tls::Certificate<'static>> = rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
        .collect();
    anyhow::ensure!(!roots.is_empty(), "no root certificates in the operating system's trust store");
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(&roots)).build();
    // A silent network must not hang the miner: give up on a connection after 15 s and on a missing answer after 60 s.
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_response(Some(std::time::Duration::from_secs(60)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent.get(url).call()?;
    Ok(response.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec()?)
}

#[cfg(target_arch = "x86_64")]
fn host_has(feature: &str) -> bool {
    match feature {
        "avx512f" => std::is_x86_feature_detected!("avx512f"),
        "avx2" => std::is_x86_feature_detected!("avx2"),
        _ => false,
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn host_has(_feature: &str) -> bool {
    false
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn package(engine: &[u8]) -> Vec<u8> {
        let manifest = swanomaly_pkg::public_manifest(include_str!("../../../tables/atm-11/v1/manifest.toml")).unwrap();
        let mut engines = BTreeMap::new();
        for name in engine_abi::host_candidates(host_has("avx512f"), host_has("avx2")) {
            engines.insert((*name).to_string(), engine.to_vec());
        }
        let input = swanomaly_pkg::PackageInput { manifest_public: manifest, engines, ..Default::default() };
        swanomaly_pkg::build(&input, &swanomaly_pkg::devnet_release_key()).unwrap()
    }

    #[test]
    fn file_urls_decode_escapes_and_windows_drive_letters() {
        assert_eq!(file_url_path("/tmp/a/b"), PathBuf::from("/tmp/a/b"));
        assert_eq!(file_url_path("/C:/Users/me/My%20Dir/cdn"), PathBuf::from("C:/Users/me/My Dir/cdn"));
        assert_eq!(file_url_path("/x/100%"), PathBuf::from("/x/100%"));
    }

    #[test]
    fn packages_resolve_from_sources_and_cache_by_registry_hash() {
        let dir = tempfile::tempdir().unwrap();
        let cdn = dir.path().join("cdn");
        std::fs::create_dir_all(&cdn).unwrap();
        let archive = package(b"engine bytes");
        let hash = package_hash(&archive);
        std::fs::write(cdn.join(format!("{}.aurpkg", hex::encode(hash))), &archive).unwrap();
        let source = format!("file://{}", cdn.display());
        let p = Packages::new(dir.path().join("cache"), vec![source], vec![], None, Network::Devnet);
        let pkg = p.resolve((1011, 1), hash).unwrap().expect("found on the source");
        assert!(dir.path().join("cache").join(format!("{}.aurpkg", hex::encode(hash))).exists(), "cached");
        if let Some((_, path)) = p.engine_file(&pkg, false).unwrap() {
            assert_eq!(std::fs::read(path).unwrap(), b"engine bytes");
        }
        // Another hash on chain: the cached package is not it.
        assert!(p.resolve((1011, 1), [7; 32]).unwrap().is_none());
        // Testnet without a configured release key loads nothing.
        let t = Packages::new(dir.path().join("cache"), vec![], vec![], None, Network::Testnet);
        assert!(t.resolve((1011, 1), hash).unwrap().is_none());
    }

    #[test]
    fn devnet_accepts_a_signed_local_package_when_genesis_has_no_hash() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("atm.aurpkg");
        std::fs::write(&file, package(b"x")).unwrap();
        let devnet = Packages::new(dir.path().join("c"), vec![], vec![file.clone()], None, Network::Devnet);
        assert!(devnet.resolve((1011, 1), [0; 32]).unwrap().is_some());
        let key = Some(swanomaly_crypto::ed25519::KeyPair::from_secret(&[5; 32]).public_key());
        let wrong_key = Packages::new(dir.path().join("c"), vec![], vec![file], key, Network::Devnet);
        assert!(wrong_key.resolve((1011, 1), [0; 32]).unwrap().is_none(), "unsigned by the configured key");
    }
}
