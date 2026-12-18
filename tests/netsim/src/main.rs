//! `swanomaly-netsim`: runs one deterministic network scenario and prints its report.
//!
//! Usage: `swanomaly-netsim <seed> <blocks> [mainnet-ramp]` — the standard scenario of §21.4
//! (ADR 0016); `mainnet-ramp` adds the mainnet slow start to the devnet genesis.
//! Exits with status 1 when any invariant was violated.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).map_or(Ok(1), |s| s.parse())?;
    let blocks: u64 = args.get(2).map_or(Ok(2_000), |s| s.parse())?;
    let mainnet_ramp = match args.get(3).map(String::as_str) {
        None => false,
        Some("mainnet-ramp") => true,
        Some(other) => anyhow::bail!("unknown option {other}"),
    };
    let config = swanomaly_netsim::Config { mainnet_ramp, ..swanomaly_netsim::Config::standard(seed, blocks) };
    let report = swanomaly_netsim::run(config)?;
    println!("{}", serde_json::to_string_pretty(&report.summary)?);
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(peak) = status.lines().find(|l| l.starts_with("VmHWM"))
    {
        println!("peak memory: {}", peak.trim_start_matches("VmHWM:").trim());
    }
    for f in &report.faults {
        println!("FAULT {f}");
    }
    if !report.faults.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}
