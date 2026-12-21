//! `swanomaly-link`: link a testnet address to the mainnet address that is to be paid by the testnet program (ADR 0147).
//!
//!   `swanomaly-link sign (--mainnet-address <swnm1...> | --same-words) [--index 0] [--classic] [--out claim.json]`
//!       `--same-words` pays the mainnet address that the same 24 words give in a mainnet wallet (no mainnet wallet is needed yet).
//!       reads the 24-word recovery phrase of the testnet wallet from standard input (one line), prints or writes the claim.
//!       Nothing secret is in the claim and nothing is sent anywhere. Run it on your own computer, and never paste the phrase anywhere else.
//!   `swanomaly-link verify <claim.json>...`   checks claims with no secret (also a directory of `*.json`).
//!   `swanomaly-link collect <dir> --out linked.json`   keeps the valid claims of a directory, one per testnet address.

#![allow(clippy::expect_used, reason = "a command-line tool: a failure prints its message and stops")]

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use swanomaly_desktop_core::link::{Claim, same_words_mainnet_address, sign_claim, verify_claim};

fn usage() -> ! {
    eprintln!(
        "usage:\n  swanomaly-link sign (--mainnet-address <addr> | --same-words) [--index N] [--classic] [--out FILE]   (phrase on stdin)\n  swanomaly-link verify <claim.json|dir>...\n  swanomaly-link collect <dir> --out FILE"
    );
    std::process::exit(2)
}

fn files(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            let mut names: Vec<PathBuf> = std::fs::read_dir(path).map_or_else(
                |_| Vec::new(),
                |d| {
                    d.filter_map(Result::ok)
                        .map(|e| e.path())
                        .filter(|f| f.extension().is_some_and(|x| x == "json"))
                        .collect()
                },
            );
            names.sort();
            out.extend(names);
        } else {
            out.push(path.to_path_buf());
        }
    }
    out
}

fn read_claim(path: &Path) -> Result<Claim, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if text.len() > 20_000 {
        return Err("file too large for a claim".into());
    }
    serde_json::from_str(&text).map_err(|e| format!("not a claim: {e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let rest = &args[1..];
    let opt = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned();
    match cmd.as_str() {
        "sign" => {
            let same_words = rest.iter().any(|a| a == "--same-words");
            let given = opt("--mainnet-address");
            if same_words == given.is_some() {
                usage()
            }
            let index: u32 = opt("--index").map_or(0, |v| v.parse().unwrap_or_else(|_| usage()));
            let classic = rest.iter().any(|a| a == "--classic");
            eprintln!(
                "Type or paste the 24 words of your TESTNET wallet on one line, then Enter (nothing is sent anywhere):"
            );
            let mut phrase = String::new();
            std::io::stdin().lock().read_line(&mut phrase).expect("reading the phrase");
            let mainnet = match given {
                Some(m) => m,
                None => match same_words_mainnet_address(phrase.trim(), index) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("refused: {e}");
                        std::process::exit(1)
                    }
                },
            };
            let claim = match sign_claim(phrase.trim(), index, classic, &mainnet) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("refused: {e}");
                    std::process::exit(1)
                }
            };
            let json = serde_json::to_string_pretty(&claim).expect("claim serialises");
            match opt("--out") {
                Some(path) => {
                    std::fs::write(&path, format!("{json}\n")).expect("writing the claim");
                    eprintln!("claim for {} -> {} written to {path}", claim.testnet_address, claim.mainnet_address);
                }
                None => println!("{json}"),
            }
        }
        "verify" => {
            let mut bad = 0;
            for path in files(rest) {
                match read_claim(&path).and_then(|c| verify_claim(&c).map(|()| c).map_err(|e| e.to_string())) {
                    Ok(c) => println!("OK    {} -> {}", c.testnet_address, c.mainnet_address),
                    Err(e) => {
                        bad += 1;
                        println!("FAIL  {}: {e}", path.display());
                    }
                }
            }
            std::process::exit(i32::from(bad > 0));
        }
        "collect" => {
            let (Some(dir), Some(out)) = (rest.first(), opt("--out")) else { usage() };
            // One mainnet address per testnet address: two valid claims that disagree are both set aside for a human to resolve.
            // A claim that verifies has both addresses in their canonical spelling (nothing trimmed, lower case, zero padding), so the
            // strings below are the one spelling of the addresses they name: a spelling variant is refused here, with its reason.
            let mut by_testnet: BTreeMap<String, Vec<Claim>> = BTreeMap::new();
            let mut refused = 0;
            for path in files(std::slice::from_ref(dir)) {
                match read_claim(&path).and_then(|c| verify_claim(&c).map(|()| c).map_err(|e| e.to_string())) {
                    Ok(c) => by_testnet.entry(c.testnet_address.clone()).or_default().push(c),
                    Err(e) => {
                        refused += 1;
                        eprintln!("refused {}: {e}", path.display());
                    }
                }
            }
            let mut linked = Vec::new();
            let mut conflicts = Vec::new();
            for (t, claims) in by_testnet {
                let mains: std::collections::BTreeSet<&str> =
                    claims.iter().map(|c| c.mainnet_address.as_str()).collect();
                if mains.len() == 1 {
                    linked.push(
                        serde_json::json!({ "testnet_address": t, "mainnet_address": claims[0].mainnet_address }),
                    );
                } else {
                    conflicts.push(t);
                }
            }
            let doc = serde_json::json!({ "format": "swanomaly-testnet-links/1", "links": linked, "conflicts": conflicts, "refused_files": refused });
            let mut f = std::fs::File::create(&out).expect("creating the output");
            writeln!(f, "{}", serde_json::to_string_pretty(&doc).expect("json")).expect("writing");
            println!(
                "{} links, {} conflicts, {refused} refused files -> {out}",
                doc["links"].as_array().map_or(0, Vec::len),
                conflicts.len()
            );
        }
        _ => usage(),
    }
}
