//! Miner configuration (§12.8). Every section of the example is accepted; settings that need a
//! later gate (GPU engines, signed updates) are reported at start.

use serde::Deserialize;

/// The configuration file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Node to take work from.
    pub node: NodeSection,
    /// Payout.
    pub wallet: WalletSection,
    /// Devices.
    #[serde(default)]
    pub devices: Devices,
    /// Update channel.
    #[serde(default)]
    pub updates: Option<Updates>,
    /// Table packages (ADR 0021).
    #[serde(default)]
    pub packages: Option<PackagesSection>,
}

/// `[packages]`: where table packages come from and who signs them (§9.12).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackagesSection {
    /// Cache directory.
    #[serde(default)]
    pub cache: Option<std::path::PathBuf>,
    /// Package CDN and mirrors (`https://…` or `file://…`).
    #[serde(default)]
    pub sources: Vec<String>,
    /// Release public key (hex), or `devnet`.
    #[serde(default)]
    pub release_key: Option<String>,
    /// Fall back to the built-in reference engines.
    #[serde(default = "yes")]
    pub builtin: bool,
}

impl Default for PackagesSection {
    fn default() -> Self {
        PackagesSection { cache: None, sources: Vec::new(), release_key: None, builtin: true }
    }
}

/// `[node]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSection {
    /// gRPC endpoint, for example `http://127.0.0.1:28546`.
    pub endpoint: String,
}

/// `[wallet]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalletSection {
    /// Bech32m payout address: a hybrid address (version 0x01, quantum-resistant, the default of the wallets) or a classical one (version
    /// 0x00); the miner accepts both.
    pub payout_address: String,
    /// Pool address. Set, the miner works for that pool: it refuses templates that do not pay it, and `payout_address` is the address the
    /// pool pays its part to (`--pool` on the command line).
    #[serde(default)]
    pub pool_address: Option<String>,
}

/// `[devices]`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Devices {
    /// Which devices mine. Unset: what `cpu.enabled` and `gpu.enabled` say (with both, each table is mined by the faster one).
    #[serde(default)]
    pub mode: Option<Mode>,
    /// CPU engine.
    #[serde(default)]
    pub cpu: Cpu,
    /// GPU engines.
    #[serde(default)]
    pub gpu: Option<Gpu>,
}

/// Which devices mine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Mode {
    /// Detects the hardware: for each table, measures the CPU, the NVIDIA cards and both together, and keeps the fastest.
    #[serde(rename = "auto")]
    Auto,
    /// The processor only (Intel or AMD).
    #[serde(rename = "cpu")]
    Cpu,
    /// The NVIDIA cards only.
    #[serde(rename = "gpu")]
    Gpu,
    /// The processor and the NVIDIA cards at the same time.
    #[serde(rename = "cpu+gpu")]
    CpuGpu,
}

impl std::str::FromStr for Mode {
    type Err = String;

    fn from_str(text: &str) -> Result<Mode, String> {
        match text {
            "auto" => Ok(Mode::Auto),
            "cpu" => Ok(Mode::Cpu),
            "gpu" => Ok(Mode::Gpu),
            "cpu+gpu" | "both" => Ok(Mode::CpuGpu),
            _ => Err(format!("{text:?} is not a mode: auto, cpu, gpu or cpu+gpu")),
        }
    }
}

/// `cpu = { … }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cpu {
    /// Mine on the CPU.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// `"auto"` (all cores) or a count.
    #[serde(default)]
    pub threads: Threads,
}

impl Default for Cpu {
    fn default() -> Self {
        Cpu { enabled: true, threads: Threads::default() }
    }
}

const fn yes() -> bool {
    true
}

/// Thread count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Threads {
    /// One per logical core.
    #[default]
    Auto,
    /// A fixed count.
    Count(usize),
}

impl<'de> Deserialize<'de> for Threads {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Count(usize),
        }
        match Raw::deserialize(d)? {
            Raw::Text(t) if t == "auto" => Ok(Threads::Auto),
            Raw::Text(t) => Err(serde::de::Error::custom(format!("threads must be \"auto\" or a number, not {t:?}"))),
            Raw::Count(0) => Err(serde::de::Error::custom("threads must be at least 1")),
            Raw::Count(n) => check_threads(n, max_threads()).map(Threads::Count).map_err(serde::de::Error::custom),
        }
    }
}

/// The most worker threads accepted on this machine: four per logical core, and at least 16. A count beyond that only wastes memory (one
/// engine instance per thread) and is nearly always a typo or a pasted number (review 2026-12-19, L-6).
#[must_use]
pub fn max_threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get).saturating_mul(4).max(16)
}

/// Checks a thread count against `max`.
///
/// # Errors
/// A plain explanation when `n` is above `max`.
pub fn check_threads(n: usize, max: usize) -> Result<usize, String> {
    if n > max {
        return Err(format!(
            "threads must be at most {max} on this machine (four per logical core, at least 16), not {n}"
        ));
    }
    Ok(n)
}

impl Threads {
    /// Refuses a fixed count above [`max_threads`].
    ///
    /// # Errors
    /// A plain explanation of the limit.
    pub fn validated(self) -> Result<Threads, String> {
        match self {
            Threads::Count(n) => check_threads(n, max_threads()).map(Threads::Count),
            Threads::Auto => Ok(self),
        }
    }

    /// The number of worker threads.
    #[must_use]
    pub fn resolve(self) -> usize {
        match self {
            Threads::Auto => std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
            Threads::Count(n) => n,
        }
    }
}

/// `gpu = { … }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gpu {
    /// Mine on GPUs.
    #[serde(default)]
    pub enabled: bool,
    /// CUDA indices of the cards; empty: every NVIDIA card.
    #[serde(default)]
    pub devices: Vec<u32>,
    /// Power limit in watts.
    #[serde(default)]
    pub power_limit_w: Option<u32>,
    /// Temperature limit in °C.
    #[serde(default)]
    pub temp_limit_c: Option<u32>,
}

/// `[updates]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Updates {
    /// `stable`, `beta` or `nightly`.
    pub channel: Channel,
}

/// Update channel (§12.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Stable.
    Stable,
    /// Beta.
    Beta,
    /// Nightly.
    Nightly,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spec_example_parses() -> Result<(), toml::de::Error> {
        let c: Config = toml::from_str(
            r#"
[node]
endpoint = "https://node.example:9944"

[wallet]
# A hybrid address (the wallets create these by default); a classical address is accepted too.
payout_address = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh"

[devices]
cpu = { enabled = true, threads = "auto" }
gpu = { enabled = true, power_limit_w = 220, temp_limit_c = 78 }

[updates]
channel = "stable"
"#,
        )?;
        assert_eq!(c.node.endpoint, "https://node.example:9944");
        assert_eq!(c.wallet.payout_address, "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh");
        assert_eq!(c.devices.cpu.threads, Threads::Auto);
        assert_eq!(c.devices.gpu.and_then(|g| g.power_limit_w), Some(220));
        assert_eq!(c.updates.map(|u| u.channel), Some(Channel::Stable));
        Ok(())
    }

    #[test]
    fn minimal_and_invalid() {
        let c: Config =
            toml::from_str("[node]\nendpoint = \"http://127.0.0.1:28546\"\n[wallet]\npayout_address = \"x\"\n[devices]\ncpu = { threads = 3 }\n")
                .expect("minimal config");
        assert!(c.devices.cpu.enabled);
        assert_eq!(c.devices.cpu.threads.resolve(), 3);
        assert!(
            toml::from_str::<Config>(
                "[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"x\"\n[devices]\ncpu = { threads = 0 }\n"
            )
            .is_err()
        );
        assert!(
            toml::from_str::<Config>("[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"x\"\n[extra]\n").is_err()
        );
        assert!(
            toml::from_str::<Config>(
                "[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"x\"\n[updates]\nchannel = \"alpha\"\n"
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod pool_tests {
    use super::*;

    #[test]
    fn the_pool_address_is_optional_and_read_from_the_wallet_section() {
        let solo: Config = toml::from_str("[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"a\"\n").unwrap();
        assert_eq!(solo.wallet.pool_address, None);
        let pooled: Config =
            toml::from_str("[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"a\"\npool_address = \"p\"\n")
                .unwrap();
        assert_eq!(pooled.wallet.pool_address.as_deref(), Some("p"));
    }
}

#[cfg(test)]
mod thread_limit_tests {
    use super::*;

    /// Review 2026-12-19, L-6: a pasted or mistyped thread count is refused with a clear message.
    #[test]
    fn an_absurd_thread_count_is_refused() {
        let text = |n: &str| {
            format!(
                "[node]\nendpoint = \"x\"\n[wallet]\npayout_address = \"x\"\n[devices]\ncpu = {{ threads = {n} }}\n"
            )
        };
        let error = toml::from_str::<Config>(&text("100000000")).unwrap_err().to_string();
        assert!(error.contains("threads"), "{error}");
        assert!(toml::from_str::<Config>(&text("4")).is_ok());
        assert!(check_threads(17, 16).unwrap_err().contains("at most 16"));
        assert_eq!(check_threads(16, 16), Ok(16));
        assert!(Threads::Count(100_000_000).validated().is_err());
        assert_eq!(Threads::Auto.validated(), Ok(Threads::Auto));
    }
}
