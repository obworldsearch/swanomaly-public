//! For the command-line program: what a command-line miner running on the same computer is using, so that mining keeps priority.
//! Linux only (the process list under `/proc`); elsewhere the person says it on the command line.

use crate::worker::Host;

/// What a `swanomaly-miner` started with `args` uses on a machine of `cores` logical cores, erring on the side of mining: without
/// `--threads` it may take every core, and with `--gpu` or a configuration file it may take the graphics card.
#[must_use]
pub fn miner_use(args: &[String], cores: usize) -> Host {
    let after = |flag: &str| {
        args.iter().enumerate().find_map(|(i, a)| match a.strip_prefix(flag)? {
            "" => args.get(i + 1).map(String::as_str),
            rest => rest.strip_prefix('='),
        })
    };
    let has = |flag: &str| args.iter().any(|a| a == flag || a.strip_prefix(flag).is_some_and(|r| r.starts_with('=')));
    Host {
        mining_threads: after("--threads").and_then(|t| t.parse().ok()).unwrap_or(cores).min(cores),
        gpu_mining: has("--gpu") || has("--config"),
        pause: None,
    }
}

/// The command-line miners running on this computer together; nothing in use when there is none or the system cannot tell.
#[must_use]
pub fn running_miners(cores: usize) -> Host {
    let mut all = Host::default();
    if !cfg!(target_os = "linux") {
        return all;
    }
    let Ok(processes) = std::fs::read_dir("/proc") else { return all };
    for process in processes.filter_map(Result::ok) {
        // The kernel keeps 15 characters of a program's name: "swanomaly-miner" is exactly that.
        if std::fs::read_to_string(process.path().join("comm")).is_ok_and(|n| n.trim_end() == "swanomaly-miner") {
            let line = std::fs::read(process.path().join("cmdline")).unwrap_or_default();
            let args: Vec<String> = line.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
            let one = miner_use(&args, cores);
            all.mining_threads = (all.mining_threads + one.mining_threads).min(cores);
            all.gpu_mining |= one.gpu_mining;
        }
    }
    all
}
