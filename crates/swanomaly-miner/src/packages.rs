//! Table packages for the miner (§9.12, §12.3 step 1, §12.7, ADR 0021): find the package of the
//! drawn table, check it against the on-chain `package_hash` and the release key, and extract the
//! best engine for this host.
//!
//! Lookup order: the local cache, packages given on the command line, then each source (the
//! package CDN and its mirror, `https://…` or `file://…`) at `<source>/<package_hash>.aurpkg`.
//! On devnet, where genesis records no package hashes, a package given on the command line is
//! accepted for the table its manifest names once its release signature verifies.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;

use swanomaly_pkg::{Package, open, package_hash};
use swanomaly_primitives::Network;
use swanomaly_primitives::hash::Hash;

/// Largest package downloaded.
const MAX_DOWNLOAD: u64 = 600 << 20;

/// How long one download may take in all (a 600 MB package on a slow line), and how long it may go without a single byte arriving.
/// Without them a source that sends its headers and then stalls holds the miner for ever (review 2026-12-19, M-1).
#[derive(Debug, Clone, Copy)]
struct DownloadLimits {
    total: Duration,
    stall: Duration,
}

impl Default for DownloadLimits {
    fn default() -> DownloadLimits {
        DownloadLimits { total: Duration::from_secs(600), stall: Duration::from_secs(60) }
    }
}

/// Where packages come from and who must have signed them.
pub struct Packages {
    cache: PathBuf,
    sources: Vec<String>,
    local: Vec<PathBuf>,
    release_key: Option<[u8; 32]>,
    network: Network,
    limits: DownloadLimits,
    /// Set when the miner stops: a download in progress is abandoned at once.
    cancel: Arc<AtomicBool>,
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
        Packages {
            cache,
            sources,
            local,
            release_key,
            network,
            limits: DownloadLimits::default(),
            cancel: Arc::default(),
        }
    }

    #[cfg(test)]
    fn with_limits(mut self, limits: DownloadLimits) -> Packages {
        self.limits = limits;
        self
    }

    /// The flag that abandons a download in progress and every download after it (set when the miner stops).
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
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
        // The local packages first, then the sources one after the other: the next one is tried only when the previous gave nothing usable.
        let origins = self
            .local
            .iter()
            .map(|path| (path.display().to_string(), Some(path.clone())))
            .chain(self.sources.iter().map(|source| (format!("{}/{name}", source.trim_end_matches('/')), None)));
        for (origin, local) in origins {
            if self.cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let bytes = match local {
                Some(path) => std::fs::read(path).map_err(anyhow::Error::from),
                None => self.download(&origin, table.0),
            };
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
                    create_private_dir(&self.cache)?;
                    write_replacing(&cached, &bytes, false)?;
                    tracing::info!(%origin, table = table.0, "package verified and cached");
                    return Ok(Some(pkg));
                }
                Err(e) => tracing::warn!(%origin, error = %e, "package refused"),
            }
        }
        Ok(None)
    }

    /// Downloads the package at `url`, within the download limits.
    fn download(&self, url: &str, table: u32) -> anyhow::Result<Vec<u8>> {
        tracing::info!(table, %url, "package not in the cache: downloading it");
        let started = Instant::now();
        let bytes = fetch(url, self.limits, &self.cancel)?;
        tracing::info!(table, bytes = bytes.len(), seconds = started.elapsed().as_secs(), "package downloaded");
        Ok(bytes)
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
        create_private_dir(&dir)?;
        // The whole 32-byte hash is in the name, and a file already at that name is trusted only if its bytes are the engine of the package
        // (review 2026-12-19, L-1): the file is loaded as native code, so whatever else sits at the name is replaced.
        let path = dir.join(format!("{}-{}-{}", package.manifest.table.id, blake3::hash(bytes).to_hex(), name));
        if !std::fs::read(&path).is_ok_and(|on_disk| on_disk == bytes) {
            write_replacing(&path, bytes, true)?;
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

/// Downloads `url` (or reads a `file://` URL) within `limits`, and gives up as soon as `cancel` is set. The transfer runs on its own thread
/// and this function waits for it with a deadline, so neither a stalled server nor a Ctrl-C can hold the caller: an abandoned transfer ends
/// by itself at its own timeouts.
fn fetch(url: &str, limits: DownloadLimits, cancel: &AtomicBool) -> anyhow::Result<Vec<u8>> {
    if let Some(rest) = url.strip_prefix("file://") {
        return Ok(std::fs::read(file_url_path(rest))?);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let target = url.to_owned();
    std::thread::Builder::new().name("swanomaly-download".into()).spawn(move || {
        let _ = tx.send(download(&target, limits));
    })?;
    let deadline = Instant::now() + limits.total;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                anyhow::ensure!(!cancel.load(Ordering::Relaxed), "download cancelled");
                anyhow::ensure!(Instant::now() < deadline, "no complete answer within {} s", limits.total.as_secs());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                anyhow::bail!("the download stopped without an answer")
            }
        }
    }
}

fn download(url: &str, limits: DownloadLimits) -> anyhow::Result<Vec<u8>> {
    // Server certificates are checked against the operating system's trust store (no bundled
    // root data, §22.3).
    let roots: Vec<ureq::tls::Certificate<'static>> = rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
        .collect();
    anyhow::ensure!(!roots.is_empty(), "no root certificates in the operating system's trust store");
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(&roots)).build();
    // A silent network must not hang the miner: give up on a connection after 15 s, on a missing answer after 60 s, on a transfer that
    // sends nothing for `stall`, and on any download that takes more than `total`.
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(limits.stall))
        .timeout_global(Some(limits.total))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent.get(url).call()?;
    Ok(response.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec()?)
}

/// Creates a directory (and its parents) that only the user can enter, when it does not exist yet.
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Writes `bytes` to `path` (executable when `executable`) without ever following a link that someone planted: the bytes go to a new
/// file (`create_new`) next to `path`, which then replaces whatever is at `path` in one step.
pub(crate) fn write_replacing(path: &Path, bytes: &[u8], executable: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let create = || std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp);
    let mut file = match create() {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // A leftover (or a planted link) at the temporary name: remove the name itself, never what it points to.
            std::fs::remove_file(&tmp)?;
            create()?
        }
        Err(e) => return Err(e),
    };
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if executable {
        make_executable(&tmp)?;
    }
    std::fs::rename(&tmp, path)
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

    /// Review 2026-12-19, L-1: the engine file is checked against the package every time, not trusted because it exists.
    #[test]
    fn a_planted_engine_file_is_replaced_before_it_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let archive = package(b"genuine engine bytes");
        let hash = package_hash(&archive);
        let p = Packages::new(dir.path().join("cache"), vec![], vec![], None, Network::Devnet);
        let pkg = open(&archive, Some(&hash), &swanomaly_pkg::devnet_release_key().public_key(), (1011, 1)).unwrap();
        let (_, path) = p.engine_file(&pkg, false).unwrap().unwrap();
        std::fs::write(&path, b"PLANTED").unwrap(); // what a writer of a shared cache directory can do
        let (_, again) = p.engine_file(&pkg, false).unwrap().unwrap();
        assert_eq!(
            std::fs::read(&again).unwrap(),
            b"genuine engine bytes",
            "the planted file must not reach the loader"
        );
    }

    /// A server that sends its headers and a few bytes of the body, then goes quiet.
    fn stalling_server() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf);
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\nabc");
                    let _ = s.flush();
                    std::thread::sleep(std::time::Duration::from_secs(120));
                });
            }
        });
        format!("http://{}:{port}/x.aurpkg", std::net::Ipv4Addr::LOCALHOST)
    }

    const QUICK: DownloadLimits = DownloadLimits { total: Duration::from_secs(3), stall: Duration::from_secs(1) };

    /// Review 2026-12-19, M-1: a source that stalls on the body must not hold the download for ever.
    #[test]
    fn a_source_that_stalls_on_the_body_does_not_block_the_download() {
        let url = stalling_server();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&url, QUICK, &AtomicBool::new(false)).map(|b| b.len()).map_err(|e| e.to_string()));
        });
        let got = rx.recv_timeout(Duration::from_secs(8));
        assert!(matches!(got, Ok(Err(_))), "the download must give up by itself: {got:?}");
    }

    /// Review 2026-12-19, M-1: stopping the miner abandons a download that is still in progress (Ctrl-C was ignored).
    #[test]
    fn a_download_in_progress_is_abandoned_when_the_miner_stops() {
        let url = stalling_server();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::Relaxed);
        });
        let long = DownloadLimits { total: Duration::from_secs(600), stall: Duration::from_secs(600) };
        let began = Instant::now();
        let error = fetch(&url, long, &cancel).unwrap_err().to_string();
        assert!(error.contains("cancelled"), "{error}");
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    }

    /// Review 2026-12-19, M-1: a source that stalls costs its timeout, then the next source is tried.
    #[test]
    fn a_stalled_source_is_skipped_for_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        let cdn = dir.path().join("cdn");
        std::fs::create_dir_all(&cdn).unwrap();
        let archive = package(b"engine bytes");
        let hash = package_hash(&archive);
        std::fs::write(cdn.join(format!("{}.aurpkg", hex::encode(hash))), &archive).unwrap();
        let stalled = stalling_server();
        let stalled = stalled.rsplit_once('/').unwrap().0.to_owned();
        let sources = vec![stalled, format!("file://{}", cdn.display())];
        let p = Packages::new(dir.path().join("cache"), sources, vec![], None, Network::Devnet).with_limits(QUICK);
        let began = Instant::now();
        assert!(p.resolve((1011, 1), hash).unwrap().is_some(), "the second source has the package");
        assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    }

    /// The mainnet has two sources on two servers: with the first one down (nothing answers there), the second gives the package.
    #[test]
    fn a_source_that_is_down_is_skipped_for_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        let cdn = dir.path().join("cdn");
        std::fs::create_dir_all(&cdn).unwrap();
        let archive = package(b"engine bytes");
        let hash = package_hash(&archive);
        std::fs::write(cdn.join(format!("{}.aurpkg", hex::encode(hash))), &archive).unwrap();
        // A port that was just free and is closed again: the connection is refused, as with a server that is off.
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let sources = vec![format!("http://{gone}/packages"), format!("file://{}", cdn.display())];
        let p = Packages::new(dir.path().join("cache"), sources, vec![], None, Network::Devnet).with_limits(QUICK);
        assert!(p.resolve((1011, 1), hash).unwrap().is_some(), "the second source has the package");
    }

    /// Review 2026-12-19, L-1: a link planted at the temporary name of the engine file is not followed.
    #[cfg(unix)]
    #[test]
    fn a_planted_link_at_the_temporary_name_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"precious").unwrap();
        let target = dir.path().join("engine.so");
        let tmp = dir.path().join(format!("engine.so.{}.tmp", std::process::id()));
        std::os::unix::fs::symlink(&victim, &tmp).unwrap();
        write_replacing(&target, b"engine", true).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert_eq!(std::fs::read(&target).unwrap(), b"engine");
    }
}
