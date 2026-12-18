//! `swanomaly-pkg`: build, sign and verify table packages (§9.12, Appendix B.8).

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};

use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_pkg::{PackageInput, build, devnet_release_key, manifest_hash, open, package_hash, public_manifest};

#[derive(Parser)]
#[command(name = "swanomaly-pkg", version, about = "Table packages: build, sign, verify (§9.12)")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Writes `manifest.public.toml` from a table's restricted `manifest.toml` ([table] and [public] only).
    Manifest {
        /// The restricted manifest.
        #[arg(long)]
        from: PathBuf,
        /// Output file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Builds and signs a package; prints `package_hash` and `manifest_hash`.
    Build {
        /// `manifest.public.toml`.
        #[arg(long)]
        manifest: PathBuf,
        /// Engine `<name>=<file>`, repeatable (for example `linux-x86_64.so=target/release/libengine.so`).
        #[arg(long = "engine", value_parser = parse_engine)]
        engines: Vec<(String, PathBuf)>,
        /// zk guest image.
        #[arg(long)]
        zk_guest: Option<PathBuf>,
        /// Cosign bundle from CI.
        #[arg(long)]
        cosign_bundle: Option<PathBuf>,
        /// File holding the release secret key (32 bytes, hex). The production key stays in its HSM.
        #[arg(long, conflicts_with = "devnet")]
        release_secret: Option<PathBuf>,
        /// Sign with the public devnet release key.
        #[arg(long)]
        devnet: bool,
        /// Output `.aurpkg`.
        #[arg(long)]
        out: PathBuf,
    },
    /// Prints the release PUBLIC key (hex) of a release secret file, the value `--release-key` and `genesis set-packages` take.
    PublicKey {
        /// File holding the release secret key (32 bytes, hex). Only the public key is printed.
        #[arg(long)]
        release_secret: PathBuf,
    },
    /// Verifies a package against a release key and, optionally, the registry's hash.
    Verify {
        /// The package.
        package: PathBuf,
        /// Release public key (hex); `devnet` for the devnet key.
        #[arg(long)]
        release_key: String,
        /// Expected `package_hash` (hex).
        #[arg(long)]
        hash: Option<String>,
        /// Expected table id.
        #[arg(long)]
        table: u32,
        /// Expected table version.
        #[arg(long)]
        version: u32,
    },
    /// Prints `package_hash`.
    Hash {
        /// The package.
        package: PathBuf,
    },
    /// Prints the devnet release public key.
    DevnetReleaseKey,
}

fn parse_engine(s: &str) -> Result<(String, PathBuf), String> {
    let (name, path) = s.split_once('=').ok_or("expected <name>=<file>")?;
    Ok((name.to_string(), PathBuf::from(path)))
}

fn hex32(s: &str, what: &str) -> anyhow::Result<[u8; 32]> {
    hex::decode(s.trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .with_context(|| format!("{what} must be 32 bytes of hex"))
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Cmd::PublicKey { release_secret } => {
            let key = KeyPair::from_secret(&hex32(&std::fs::read_to_string(release_secret)?, "release secret")?);
            println!("{}", hex::encode(key.public_key()));
        }
        Cmd::Manifest { from, out } => {
            let public = public_manifest(
                &std::fs::read_to_string(&from).with_context(|| format!("reading {}", from.display()))?,
            )?;
            std::fs::write(&out, &public)?;
            println!("manifest_hash {}", hex::encode(manifest_hash(&public)));
        }
        Cmd::Build { manifest, engines, zk_guest, cosign_bundle, release_secret, devnet, out } => {
            let release = match (release_secret, devnet) {
                (Some(path), false) => KeyPair::from_secret(&hex32(&std::fs::read_to_string(path)?, "release secret")?),
                (None, true) => devnet_release_key(),
                _ => bail!("pass --release-secret <file> or --devnet"),
            };
            let mut input = PackageInput {
                manifest_public: std::fs::read_to_string(&manifest)?,
                engines: BTreeMap::new(),
                zk_guest: zk_guest.map(std::fs::read).transpose()?,
                cosign_bundle: cosign_bundle.map(std::fs::read).transpose()?,
            };
            for (name, path) in engines {
                input
                    .engines
                    .insert(name, std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?);
            }
            let archive = build(&input, &release)?;
            std::fs::write(&out, &archive)?;
            println!("package_hash {}", hex::encode(package_hash(&archive)));
            println!("manifest_hash {}", hex::encode(manifest_hash(&input.manifest_public)));
        }
        Cmd::Verify { package, release_key, hash, table, version } => {
            let key = if release_key == "devnet" {
                devnet_release_key().public_key()
            } else {
                hex32(&release_key, "release key")?
            };
            let expected = hash.as_deref().map(|h| hex32(h, "hash")).transpose()?;
            let pkg = open(&std::fs::read(&package)?, expected.as_ref(), &key, (table, version))?;
            println!(
                "OK {} v{}: engines {}",
                pkg.manifest.table.code,
                pkg.manifest.table.version,
                pkg.engines().collect::<Vec<_>>().join(", ")
            );
        }
        Cmd::Hash { package } => println!("{}", hex::encode(package_hash(&std::fs::read(package)?))),
        Cmd::DevnetReleaseKey => println!("{}", hex::encode(devnet_release_key().public_key())),
    }
    Ok(())
}
