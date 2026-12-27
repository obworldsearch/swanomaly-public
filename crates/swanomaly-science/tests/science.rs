//! What the optional scientific computing must hold: the same integers as the hub, off unless turned on, nothing but bounded jobs of
//! the one known kind accepted, and mining first.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use swanomaly_science::beside::miner_use;
use swanomaly_science::gpu::Gpu;
use swanomaly_science::hub::{Hub, HubError, Identity, check_url};
use swanomaly_science::unit::{Commitment, Records, Unit, derive, model_id, train};
use swanomaly_science::{CONSENT_VERSION, Host, Science, Settings, State, allowance};

fn bytes(v: &Value) -> Vec<u8> {
    hex::decode(v.as_str().unwrap()).unwrap()
}

fn array32(v: &Value) -> [u8; 32] {
    bytes(v).try_into().unwrap()
}

fn weights(v: &Value) -> Vec<i32> {
    v.as_array().unwrap().iter().map(|w| i32::try_from(w.as_i64().unwrap()).unwrap()).collect()
}

fn small(v: &Value) -> u32 {
    u32::try_from(v.as_u64().unwrap()).unwrap()
}

/// `vectors.json` was written by the hub's own Python code (`tools/science-hub`): derivation, training, scores, Merkle root and
/// proofs must be the same bit for bit, or the hub would refuse every unit.
#[test]
fn a_unit_computes_as_the_hub_recomputes_it() {
    let v: Value = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let records = Records::parse(&bytes(&v["records"])).unwrap();
    let u = &v["unit"];
    let unit = Unit {
        unit_no: u["unit_no"].as_u64().unwrap(),
        count: small(&u["count"]),
        steps: small(&u["steps"]),
        batch: small(&u["batch"]),
        hidden: small(&u["hidden"]) as usize,
        weights: weights(&u["weights"]),
    };
    unit.check(records.dim, unit.count).unwrap();
    assert_eq!(model_id(unit.hidden, &unit.weights), array32(&v["champion"]));
    let seed = unit.seed(&records.sha256, &array32(&v["miner"]));
    assert_eq!(seed, array32(&v["seed"]));
    let trained: Vec<_> = (0..unit.count)
        .map(|j| train(&records, derive(records.dim, &unit, &seed, j), unit.batch, unit.steps, &|| true).unwrap())
        .collect();
    for (j, t) in trained.iter().enumerate() {
        assert_eq!(model_id(t.hidden, &t.weights), array32(&v["models"][j]), "candidate {j}");
        assert_eq!(t.error, v["errors"][j].as_u64().unwrap(), "candidate {j}");
    }
    let c = Commitment::new(&seed, trained).unwrap();
    assert_eq!(c.root(), array32(&v["root"]));
    assert_eq!(u64::from(c.best), v["best"].as_u64().unwrap());
    assert_eq!(c.winner.weights, weights(&v["winner"]["weights"]));
    for opening in v["openings"].as_array().unwrap() {
        let j = small(&opening["index"]);
        let got: Vec<(bool, [u8; 32])> = c.open(j).unwrap().proof;
        let wanted: Vec<(bool, [u8; 32])> =
            opening["proof"].as_array().unwrap().iter().map(|p| (p[0].as_bool().unwrap(), array32(&p[1]))).collect();
        assert_eq!(got, wanted, "proof of {j}");
    }
}

#[test]
fn a_training_stops_when_asked_and_a_unit_out_of_bounds_is_refused() {
    let v: Value = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let records = Records::parse(&bytes(&v["records"])).unwrap();
    let good = Unit { unit_no: 0, count: 8, steps: 100, batch: 16, hidden: 0, weights: vec![0; records.dim + 1] };
    good.check(records.dim, 8).unwrap();
    assert!(train(&records, derive(records.dim, &good, &[1; 32], 0), 16, 100, &|| false).is_none());
    for bad in [
        Unit { count: 0, ..good.clone() },
        Unit { count: 9, ..good.clone() },
        Unit { steps: 1 << 20, ..good.clone() },
        Unit { batch: 0, ..good.clone() },
        Unit { batch: 17, ..good.clone() },
        Unit { hidden: 7, ..good.clone() },
        Unit { weights: vec![0; 3], ..good.clone() },
    ] {
        assert!(bad.check(records.dim, 8).is_err(), "{bad:?}");
    }
    let mut longer = bytes(&v["records"]);
    longer.push(0);
    assert!(Records::parse(&longer).is_err());
    assert!(Records::parse(b"SREC").is_err());
}

#[test]
fn only_https_or_this_computer_is_an_address() {
    for good in [
        "https://science.swanomaly.org",
        "https://h.example:8443/science/",
        "http://127.0.0.1:8798",
        "http://localhost:1",
        "http://[::1]:8791",
    ] {
        check_url(good).unwrap();
    }
    for bad in [
        "http://science.swanomaly.org",
        "http://127.0.0.1.example.org",
        "http://localhost@example.org",
        "https://user@example.org",
        "https://example.org/?q=1",
        "ftp://example.org",
        "https://",
        "file:///etc/passwd",
    ] {
        assert!(check_url(bad).is_err(), "{bad}");
    }
}

#[test]
fn mining_comes_first() {
    let settings = Settings { cpu_threads: 6, gpu: true, ..Settings::default() };
    let host = |mining_threads, gpu_mining| Host { mining_threads, gpu_mining, pause: None };
    let idle = allowance(&settings, &host(0, false), 8, true);
    assert_eq!((idle.cpu_threads, idle.gpu), (6, true));
    let half = allowance(&settings, &host(4, false), 8, true);
    assert_eq!((half.cpu_threads, half.gpu), (4, true));
    let card = allowance(&settings, &host(4, true), 8, true);
    assert_eq!((card.cpu_threads, card.gpu), (4, false));
    let full = allowance(&settings, &host(8, true), 8, true);
    assert_eq!((full.cpu_threads, full.gpu), (0, false));
    assert!(full.reason.unwrap().contains("mining"));
    let heated = allowance(&settings, &Host { pause: Some("too hot".into()), ..Host::default() }, 8, true);
    assert_eq!((heated.cpu_threads, heated.gpu, heated.reason.as_deref()), (0, false, Some("too hot")));
}

fn idle_host() -> Arc<dyn Fn() -> Host + Send + Sync> {
    Arc::new(Host::default)
}

#[test]
fn off_by_default_nothing_is_written_and_no_server_is_contacted() {
    let settings = Settings::default();
    assert!(!settings.enabled && settings.consent == 0 && !settings.gpu);
    let dir = tempfile::tempdir().unwrap();
    let science = Science::new(dir.path().to_owned(), idle_host(), None);
    let view = science.view();
    assert!(!science.running());
    assert_eq!(view.status.state, State::Off);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "off writes nothing");
    // Participation without the consent is refused and leaves no trace.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let wanted = Settings { enabled: true, hub_url: url.clone(), ..Settings::default() };
    assert!(science.save(&wanted).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // Saved off, with a server address: still no connection, also after a restart of the application.
    science.save(&Settings { enabled: false, hub_url: url, ..Settings::default() }).unwrap();
    drop(science);
    let again = Science::new(dir.path().to_owned(), idle_host(), None);
    std::thread::sleep(Duration::from_millis(700));
    assert!(!again.running());
    assert!(listener.accept().is_err(), "a server was contacted while off");
}

#[test]
fn an_unreachable_server_is_said_plainly_and_off_stops_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let science = Science::new(dir.path().to_owned(), idle_host(), None);
    // Nothing listens on port 1.
    let on = Settings {
        enabled: true,
        consent: CONSENT_VERSION,
        hub_url: "http://127.0.0.1:1".into(),
        ..Settings::default()
    };
    science.save(&on).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while science.view().status.state != State::Unreachable && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let status = science.view().status;
    assert_eq!(status.state, State::Unreachable, "{status:?}");
    assert!(status.detail.contains("cannot be reached") && status.detail.contains("Mining is not affected"));
    assert!(science.forget().is_err(), "not while taking part");
    science.save(&Settings { enabled: false, ..on }).unwrap();
    assert_eq!(science.view().status.state, State::Off);
    science.forget().unwrap();
}

/// A server answering each request with the next of `replies` (status line, extra header, body).
fn fake_server(replies: Vec<(&'static str, String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (status, header, body) in replies {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            // Headers, then the announced body.
            loop {
                let Ok(n) = stream.read(&mut buffer) else { return };
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_owned())
                        })
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let head =
                format!("HTTP/1.1 {status}\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    url
}

fn ok(body: &Value) -> (&'static str, String, Vec<u8>) {
    ("200 OK", String::new(), body.to_string().into_bytes())
}

fn identity() -> Identity {
    Identity { miner: "11".repeat(32), key: "22".repeat(32), public_id: None }
}

#[test]
fn the_server_gets_no_say_beyond_one_bounded_kind_of_job() {
    let task = json!({ "task": "storm", "data": "ab".repeat(32), "unit_no": 1, "count": 8, "steps": 10, "batch": 4, "hidden": 0, "weights": [0, 0] });
    let mut unknown = task.clone();
    unknown["kind"] = json!("run_program");
    let mut path = task.clone();
    path["task"] = json!("../../etc");
    let mut long = task.clone();
    long["domain"] = json!(format!("Space\u{7}{}", "x".repeat(500)));
    let url = fake_server(vec![
        ok(&unknown),
        ok(&path),
        ok(&long),
        ("302 Found", "Location: http://127.0.0.1:1/elsewhere\r\n".into(), Vec::new()),
        ("200 OK", String::new(), vec![b'x'; 300 * 1024]),
        ("200 OK", String::new(), vec![0; 4096]),
        (
            "503 Service Unavailable",
            String::new(),
            json!({ "error": "suspended", "reason": "node first" }).to_string().into_bytes(),
        ),
    ]);
    let hub = Hub::new(&url, None).unwrap();
    assert!(matches!(hub.task(&identity()), Err(HubError::Invalid(e)) if e.contains("unknown kind")));
    assert!(matches!(hub.task(&identity()), Err(HubError::Invalid(_))));
    let cleaned = hub.task(&identity()).unwrap();
    assert_eq!(cleaned.domain.chars().count(), 60);
    assert!(!cleaned.domain.contains('\u{7}'));
    assert!(hub.task(&identity()).is_err(), "a redirect is not followed");
    assert!(hub.task(&identity()).is_err(), "a reply too large is not read");
    assert!(hub.data(&[0; 32], 1024).is_err(), "a data file larger than allowed is not read");
    assert_eq!(hub.task(&identity()).unwrap_err(), HubError::Suspended("node first".into()));
}

#[test]
fn the_figures_for_everybody_are_read_from_the_public_page() {
    let stats = json!({ "schema": "x", "since": 5, "workers": { "seen_total": 3, "active_last_10_min": 2 },
                        "tasks": { "issued": 9, "returned": 8, "validated": 7 }, "kinds": [] });
    let hub = Hub::new(&fake_server(vec![ok(&stats), ok(&json!({ "schema": "x" }))]), None).unwrap();
    let c = hub.collective().unwrap();
    assert_eq!((c.since, c.identities, c.active, c.returned, c.validated), (Some(5), 3, 2, 8, 7));
    assert!(matches!(hub.collective(), Err(HubError::Invalid(_))));
}

#[test]
fn a_command_line_miner_on_the_same_computer_comes_first() {
    let args = |line: &str| -> Vec<String> { line.split(' ').map(str::to_owned).collect() };
    let all = miner_use(&args("/x/swanomaly-miner --node https://n --payout a"), 12);
    assert_eq!((all.mining_threads, all.gpu_mining), (12, false), "without --threads every core may mine");
    let some = miner_use(&args("swanomaly-miner --threads 4 --gpu"), 12);
    assert_eq!((some.mining_threads, some.gpu_mining), (4, true));
    let written = miner_use(&args("swanomaly-miner --threads=99 --config m.toml"), 12);
    assert_eq!((written.mining_threads, written.gpu_mining), (12, true));
}

/// On a machine with an NVIDIA card and a build that carries the kernel: `cargo test -p swanomaly-science -- --ignored`.
#[test]
#[ignore = "needs an NVIDIA card and the built kernel"]
fn the_graphics_card_computes_the_same_integers_as_the_processor() {
    let v: Value = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let records = Records::parse(&bytes(&v["records"])).unwrap();
    let hidden = small(&v["unit"]["hidden"]) as usize;
    let unit = Unit { unit_no: 7, count: 300, steps: 500, batch: 16, hidden, weights: weights(&v["unit"]["weights"]) };
    let seed = unit.seed(&records.sha256, &[9; 32]);
    let jobs: Vec<_> = (0..unit.count).map(|j| derive(records.dim, &unit, &seed, j)).collect();
    let mut card = Gpu::open().expect("a card and the kernel");
    let fast = card.run(&records, &jobs, unit.batch, unit.steps, &mut |_| true).unwrap().unwrap();
    for (j, job) in jobs.into_iter().enumerate() {
        let slow = train(&records, job, unit.batch, unit.steps, &|| true).unwrap();
        assert_eq!((&fast[j].weights, fast[j].error), (&slow.weights, slow.error), "candidate {j}");
    }
    assert!(card.run(&records, &[], 1, 1, &mut |_| true).is_err());
}

/// A volunteer limited to 10 MB a day, against a server that offers a data file of 20 MB.
fn volunteer_offered_20_mb(announced: bool) -> (Science, tempfile::TempDir) {
    let mut task = json!({ "task": "storm", "data": "ab".repeat(32), "unit_no": 1, "count": 8, "steps": 10, "batch": 4, "hidden": 0, "weights": [0, 0] });
    if announced {
        task["bytes"] = json!(20_000_000);
    }
    let url = fake_server(vec![
        ok(&json!({ "miner": "11".repeat(32), "key": "22".repeat(32) })),
        ok(&task),
        ("200 OK", String::new(), vec![0; 20_000_000]),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let science = Science::new(dir.path().to_owned(), idle_host(), None);
    let on = Settings {
        enabled: true,
        consent: CONSENT_VERSION,
        hub_url: url,
        network_mb_per_day: 10,
        ..Settings::default()
    };
    science.save(&on).unwrap();
    (science, dir)
}

fn wait_for(science: &Science, detail: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    while !science.view().status.detail.contains(detail) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = science.view().status;
    assert!(status.detail.contains(detail), "{status:?}");
}

#[test]
fn a_data_file_beyond_the_daily_network_limit_is_not_asked_for() {
    let (science, _dir) = volunteer_offered_20_mb(true);
    wait_for(&science, "does not fit");
    assert_eq!(science.view().status.state, State::Paused);
    assert!(science.view().history.day_bytes < 100_000, "{}", science.view().history.day_bytes);
}

#[test]
fn a_data_file_of_unannounced_size_stops_at_the_daily_network_limit() {
    let (science, _dir) = volunteer_offered_20_mb(false);
    wait_for(&science, "data file");
    let end = Instant::now() + Duration::from_secs(5);
    while science.view().history.day_bytes < 9_000_000 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let used = science.view().history.day_bytes;
    assert!((9_000_000..=10_000_000).contains(&used), "{used}");
}
