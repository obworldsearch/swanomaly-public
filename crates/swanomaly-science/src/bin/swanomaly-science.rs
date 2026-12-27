//! Voluntary scientific computing from the command line, for computers without the application (`HiveOS` rigs, Linux servers):
//! the same code as the application's "Science" screen. It is a program of its own: the miner does not change and does not start it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use swanomaly_science::beside::running_miners;
use swanomaly_science::{CONSENT_TEXT, CONSENT_VERSION, Host, Science, Settings, State, Store};

const HELP: &str = "swanomaly-science: voluntary, unpaid scientific computing. Not mining: no coins, no reward.

  swanomaly-science --opt-in [options]   take part until stopped (Ctrl-C)
  swanomaly-science history [--dir F]    what this computer contributed
  swanomaly-science forget  [--dir F]    delete the history, the identifiers and the data files

Options
  --cpu-threads N            processor threads at most (default 1; 0 keeps the processor out)
  --cpu-percent P            share of the time they work, 10 to 100 (default 50)
  --gpu                      use the NVIDIA graphics card (never while it mines)
  --gpu-percent P            share of the time it works, 10 to 100 (default 50)
  --memory-mb M              memory at most, 64 to 4096 (default 256)
  --network-mb-per-day M     network data at most, 10 to 100000 (default 200)
  --mining-threads N         processor threads used by mining on this computer
  --gpu-mining               the graphics card is mining
  --url ADDRESS              science server (default https://science.swanomaly.org)
  --explorer ADDRESS         Discovery Explorer, to print the link to your statistics
  --dir FOLDER               where the history and data are kept
  --units N                  stop after N units
  --seconds S                stop after S seconds

On Linux a swanomaly-miner running on this computer is noticed and served first. Elsewhere say --mining-threads and --gpu-mining.
Science threads run at the lowest priority. SWANOMALY_SCIENCE_CA names a certificate trusted besides the system's.";

fn default_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        set("LOCALAPPDATA")
    } else {
        set("XDG_DATA_HOME").or_else(|| set("HOME").map(|h| h.join(".local").join("share")))
    };
    base.map(|b| b.join("swanomaly-science"))
}

struct Args {
    command: Option<String>,
    opted_in: bool,
    settings: Settings,
    dir: Option<PathBuf>,
    units: Option<u64>,
    seconds: Option<u64>,
    mining_threads: Option<usize>,
    gpu_mining: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        command: None,
        opted_in: false,
        settings: Settings { enabled: true, consent: CONSENT_VERSION, ..Settings::default() },
        dir: None,
        units: None,
        seconds: None,
        mining_threads: None,
        gpu_mining: false,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        let number = |v: String| v.parse::<u32>().map_err(|e| format!("{flag}: {e}"));
        let s = &mut out.settings;
        match flag.as_str() {
            "history" | "forget" if out.command.is_none() => out.command = Some(flag),
            "--help" | "-h" => out.command = Some("help".into()),
            "--version" | "-V" => out.command = Some("version".into()),
            "--opt-in" => out.opted_in = true,
            "--gpu" => s.gpu = true,
            "--gpu-mining" => out.gpu_mining = true,
            "--url" => s.hub_url = value()?,
            "--explorer" => s.explorer_url = value()?,
            "--dir" => out.dir = Some(PathBuf::from(value()?)),
            "--cpu-threads" => s.cpu_threads = number(value()?)? as usize,
            "--cpu-percent" => s.cpu_percent = number(value()?)?,
            "--gpu-percent" => s.gpu_percent = number(value()?)?,
            "--memory-mb" => s.memory_mb = number(value()?)?,
            "--network-mb-per-day" => s.network_mb_per_day = number(value()?)?,
            "--mining-threads" => out.mining_threads = Some(number(value()?)? as usize),
            "--units" => out.units = Some(u64::from(number(value()?)?)),
            "--seconds" => out.seconds = Some(u64::from(number(value()?)?)),
            other => return Err(format!("unknown option {other} (see --help)")),
        }
    }
    Ok(out)
}

fn print_history(store: &Store) {
    let h = store.history();
    println!(
        "units accepted {}, not accepted {}, candidates {}, data {} bytes",
        h.accepted, h.refused, h.candidates, h.total_bytes
    );
    for t in h.tasks.values() {
        println!("  {}: {} (accepted {}, not accepted {})", t.domain, t.purpose, t.accepted, t.refused);
    }
    for (device, m) in &h.measured {
        println!(
            "server, {device}: {} units, {} accepted, {} models became the best",
            m.units, m.accepted, m.champions
        );
    }
    if let Some(c) = h.collective {
        println!(
            "all volunteers: {} identities seen ({} active), {} units validated of {}",
            c.identities, c.active, c.validated, c.returned
        );
    }
    for (device, r) in store.identities() {
        if let Some(id) = r.identity.public_id {
            println!("your identifier ({device}): {id}");
        }
    }
}

fn go() -> Result<(), String> {
    let args = parse(std::env::args().skip(1))?;
    match args.command.as_deref() {
        Some("help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("version") => {
            println!("swanomaly-science {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let dir = args.dir.or_else(default_dir).ok_or("name the folder with --dir")?;
    let store = Store::new(dir.clone());
    match args.command.as_deref() {
        Some("history") => {
            print_history(&store);
            return Ok(());
        }
        Some("forget") => {
            store.forget();
            println!("history, identifiers and data files deleted");
            return Ok(());
        }
        _ => {}
    }
    if !args.opted_in {
        return Err(format!("{CONSENT_TEXT}\n\nTo take part, add --opt-in (see --help)."));
    }
    let mut settings = args.settings;
    settings.check()?;
    // A run that was killed left "on" behind: it must not start again with its old limits before the new ones apply.
    store.save_settings(&Settings { enabled: false, ..settings.clone() })?;
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let (said_threads, said_gpu) = (args.mining_threads, args.gpu_mining);
    let host = Arc::new(move || {
        let found = running_miners(cores);
        Host {
            mining_threads: said_threads.unwrap_or(found.mining_threads),
            gpu_mining: said_gpu || found.gpu_mining,
            pause: None,
        }
    });
    let ca = std::env::var_os("SWANOMALY_SCIENCE_CA").map(PathBuf::from);
    let science = Science::new(dir, host, ca);
    let before = store.history().entries.last().map(|e| (e.unix, e.task.clone()));
    science.save(&settings)?;
    println!("{CONSENT_TEXT}");
    let started = Instant::now();
    let (mut last, mut said, mut shown, mut units) = (before, String::new(), false, 0u64);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let view = science.view();
        let line = format!("{:?}: {}", view.status.state, view.status.detail);
        if line != said {
            println!("{line}");
            said = line;
        }
        if !shown && !view.identifiers.is_empty() {
            match &view.statistics_link {
                Some(address) => println!("Science statistics: {address}"),
                None => {
                    for i in &view.identifiers {
                        println!("Science identity: {} ({})", i.public_id, i.device);
                    }
                }
            }
            shown = true;
        }
        // The history keeps the last entries only: what is new follows the last one printed.
        let entries = &view.history.entries;
        let seen = entries.iter().rposition(|e| last.as_ref().is_some_and(|l| (e.unix, &e.task) == (l.0, &l.1)));
        for e in entries.iter().skip(seen.map_or(0, |i| i + 1)) {
            println!(
                "unit: task {} on the {}, {} candidates, {} s, verdict {}",
                e.task, e.device, e.candidates, e.seconds, e.verdict
            );
            units += 1;
        }
        last = entries.last().map(|e| (e.unix, e.task.clone())).or(last);
        let enough = args.units.is_some_and(|n| units >= n);
        let over = args.seconds.is_some_and(|s| started.elapsed() >= Duration::from_secs(s));
        if enough || over || view.status.state == State::Stopped {
            settings.enabled = false;
            science.save(&settings)?;
            print_history(&store);
            return match (view.status.state, args.units) {
                (State::Stopped, _) => Err(view.status.detail),
                (_, Some(n)) if units < n => Err(format!("{units} unit(s) of {n} in the time given")),
                _ => Ok(()),
            };
        }
    }
}

fn main() {
    if let Err(e) = go() {
        eprintln!("swanomaly-science: {e}");
        std::process::exit(1);
    }
}
