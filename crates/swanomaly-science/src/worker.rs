//! The volunteer's loop: ask for a unit, compute it within the limits, send it, answer the check, record the verdict. It runs on its
//! own threads, below the priority of everything else, and gives way to mining: it only takes processor cores mining leaves free,
//! and never the graphics card while it mines.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::gpu::{self, Gpu};
use crate::hub::{Hub, HubError, Identity, Task};
use crate::priority::lower_this_thread;
use crate::store::{Entry, History, Registered, Settings, Store};
use crate::unit::{self, Commitment, Job, MAX_CANDIDATES, MAX_DATA_BYTES, Records, Trained};

/// How often an idle or working volunteer looks again at what it may use.
const TICK: Duration = Duration::from_millis(200);
/// Network volume kept free of the daily limit for the messages of one unit (request, result, openings).
const EXCHANGE_BYTES: u64 = 256 * 1024;
/// Refusal of this program's own when a data file does not fit in the daily network limit.
const NETWORK_LIMIT: &str = "network_limit";
/// A unit that may not be computed for this long is given up.
const GIVE_UP: Duration = Duration::from_secs(600);
/// The hub's history is asked at the first unit and then after this many units.
const ASK_HISTORY_EVERY: u32 = 5;

/// What the rest of the application is doing with the machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    /// Processor threads mining uses now.
    pub mining_threads: usize,
    /// Whether mining uses the graphics card now.
    pub gpu_mining: bool,
    /// A reason to compute nothing at all (heat, a measurement under way).
    pub pause: Option<String>,
}

/// Asks the application what it is doing.
pub type HostFn = Arc<dyn Fn() -> Host + Send + Sync>;

/// What scientific computing may use right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowance {
    /// Processor threads.
    pub cpu_threads: usize,
    /// Whether the graphics card may compute.
    pub gpu: bool,
    /// Why nothing may compute, when nothing may.
    pub reason: Option<String>,
}

/// The allowance under `settings` when the application does `host` on a machine of `cores` logical cores.
#[must_use]
pub fn allowance(settings: &Settings, host: &Host, cores: usize, gpu_present: bool) -> Allowance {
    if let Some(why) = &host.pause {
        return Allowance { reason: Some(why.clone()), ..Allowance::default() };
    }
    let free = cores.saturating_sub(host.mining_threads);
    let cpu_threads = settings.cpu_threads.min(free);
    let gpu = settings.gpu && gpu_present && !host.gpu_mining;
    let reason = (cpu_threads == 0 && !gpu).then(|| {
        if settings.cpu_threads > 0 && free == 0 {
            "every processor core is mining: a lighter power profile leaves cores to science".into()
        } else if settings.gpu && host.gpu_mining {
            "the graphics card is mining: it computes for science only when it is not".into()
        } else if settings.gpu && !gpu_present {
            "no graphics card can be used by this program: allow processor threads".into()
        } else {
            "neither the processor nor the graphics card is allowed".into()
        }
    });
    Allowance { cpu_threads, gpu, reason }
}

/// Where the volunteer stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not taking part.
    #[default]
    Off,
    /// Talking to the server.
    Connecting,
    /// Working on a unit.
    Computing,
    /// Nothing to do for the moment.
    Waiting,
    /// The limits or mining leave nothing to use.
    Paused,
    /// The server cannot be reached or asks to wait.
    Unreachable,
    /// Stopped by something the user should read.
    Stopped,
}

/// What the screen shows of the work under way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    /// Where the volunteer stands.
    pub state: State,
    /// In plain words.
    pub detail: String,
    /// Task of the unit under way.
    pub task: Option<String>,
    /// Its domain.
    pub domain: Option<String>,
    /// What it is for.
    pub purpose: Option<String>,
    /// `processor` or `graphics card`.
    pub device: Option<String>,
    /// Candidates computed in the unit under way.
    pub done: u32,
    /// Candidates of the unit.
    pub count: u32,
}

/// A lock that a panic elsewhere does not lose.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the volunteer and the screen share.
pub(crate) struct Shared {
    pub(crate) store: Store,
    pub(crate) status: Mutex<Status>,
    /// Held while the history or the identities are read and written.
    pub(crate) files: Mutex<()>,
    pub(crate) host: HostFn,
    pub(crate) cores: usize,
    /// A certificate trusted besides the system's (a hub that signs its own).
    pub(crate) ca: Option<PathBuf>,
}

/// One run of the volunteer, from turning it on to turning it off.
struct Run {
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    settings: Settings,
    hub: Hub,
    gpu: Option<Gpu>,
    units: u32,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Run {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Writes the status, unless this run is over (a later run or "off" owns it then).
    fn show(&self, state: State, detail: impl Into<String>) {
        let mut s = lock(&self.shared.status);
        if !self.stopped() {
            s.state = state;
            s.detail = detail.into();
        }
    }

    /// Waits `time`, or less if the volunteer is turned off.
    fn sleep(&self, time: Duration) {
        let end = Instant::now() + time;
        while !self.stopped() && Instant::now() < end {
            std::thread::sleep(TICK.min(end.saturating_duration_since(Instant::now())));
        }
    }

    fn allowance(&self) -> Allowance {
        allowance(&self.settings, &(self.shared.host)(), self.shared.cores, self.gpu.is_some())
    }

    fn history(&self, change: impl FnOnce(&mut History)) {
        let written = {
            let _held = lock(&self.shared.files);
            if self.stopped() {
                return;
            }
            let mut history = self.shared.store.history();
            change(&mut history);
            self.shared.store.save_history(&history)
        };
        if let Err(e) = written {
            self.show(State::Stopped, format!("the history cannot be written: {e}"));
        }
    }

    fn count_traffic(&self) {
        let bytes = self.hub.take_bytes();
        if bytes > 0 {
            self.history(|h| h.traffic(now() / 86_400, bytes));
        }
    }

    /// What is left of the daily network limit today (UTC).
    fn network_left(&self) -> u64 {
        let history = self.shared.store.history();
        let used = if history.day == now() / 86_400 { history.day_bytes } else { 0 };
        (u64::from(self.settings.network_mb_per_day) * 1_000_000).saturating_sub(used)
    }

    /// The most candidates this computer takes in a unit on the device.
    fn most_candidates(&self, on_gpu: bool) -> u32 {
        if on_gpu {
            let fit = (u64::from(self.settings.memory_mb) << 20) / gpu::BYTES_PER_CANDIDATE;
            u32::try_from(fit).unwrap_or(MAX_CANDIDATES).clamp(1, MAX_CANDIDATES)
        } else {
            u32::try_from(self.settings.cpu_threads.clamp(1, 8) * 8).unwrap_or(8)
        }
    }

    /// The identity of the device on this hub, registered if there is none or if the limit went down.
    fn identity(&self, device: &str, on_gpu: bool) -> Result<Registered, HubError> {
        let most = self.most_candidates(on_gpu);
        let hub = self.settings.hub().to_owned();
        if let Some(r) = self.shared.store.identities().get(device)
            && r.hub == hub
            && r.max_candidates <= most
        {
            return Ok(r.clone());
        }
        let identity: Identity =
            self.hub.register(on_gpu, self.settings.cpu_threads, most, &self.shared.store.held())?;
        let registered = Registered { hub, max_candidates: most, identity };
        let _held = lock(&self.shared.files);
        if !self.stopped() {
            let mut all = self.shared.store.identities();
            all.insert(device.to_owned(), registered.clone());
            self.shared.store.save_identities(&all).map_err(HubError::Invalid)?;
        }
        Ok(registered)
    }

    fn drop_identity(&self, device: &str) {
        let _held = lock(&self.shared.files);
        if self.stopped() {
            return;
        }
        let mut all = self.shared.store.identities();
        all.remove(device);
        let _ = self.shared.store.save_identities(&all);
    }

    /// The records of a task: from disk, else from the hub, checked against the announced hash either way.
    fn records(&self, task: &Task) -> Result<Records, HubError> {
        if let Some(records) = self.shared.store.data(&task.data) {
            return Ok(records);
        }
        let most = MAX_DATA_BYTES.min((self.settings.memory_mb as usize) << 20);
        if task.bytes.is_some_and(|b| b > most as u64) {
            return Err(HubError::Invalid("the data file is larger than allowed".into()));
        }
        // The limit of the day holds inside a download too: a file that does not fit is not asked for.
        self.count_traffic();
        let left = usize::try_from(self.network_left().saturating_sub(EXCHANGE_BYTES)).unwrap_or(usize::MAX);
        if task.bytes.is_some_and(|b| b > left as u64) {
            return Err(HubError::Refused(NETWORK_LIMIT.into()));
        }
        let raw = self.hub.data(&task.data, most.min(left))?;
        let records = Records::parse(&raw).map_err(HubError::Invalid)?;
        if records.sha256 != task.data {
            return Err(HubError::Invalid("the data file does not have the announced hash".into()));
        }
        if !self.stopped() {
            self.shared.store.keep_data(&task.data, &raw).map_err(HubError::Invalid)?;
        }
        Ok(records)
    }

    fn progress(&self, done: u32) {
        let mut s = lock(&self.shared.status);
        if !self.stopped() {
            s.done = done;
        }
    }

    /// Computes the candidates on the processor, with as many threads as allowed at each moment. `None` if turned off or given up.
    fn compute_cpu(&self, records: &Records, jobs: Vec<Job>, batch: u32, steps: u32) -> Option<Vec<Trained>> {
        let count = jobs.len();
        let workers = self.settings.cpu_threads.min(self.shared.cores).min(count);
        let queue = Mutex::new(jobs.into_iter().enumerate());
        let results: Mutex<Vec<Option<Trained>>> = Mutex::new(vec![None; count]);
        let permits = AtomicUsize::new(self.allowance().cpu_threads);
        let (done, left, abandon) = (AtomicU32::new(0), AtomicUsize::new(workers), AtomicBool::new(false));
        let taken = AtomicUsize::new(0);
        let percent = self.settings.cpu_percent.clamp(10, 100);
        std::thread::scope(|scope| {
            for index in 0..workers {
                let (queue, results, permits, done, left, abandon, taken) =
                    (&queue, &results, &permits, &done, &left, &abandon, &taken);
                let stop = &self.stop;
                scope.spawn(move || {
                    lower_this_thread();
                    let going = || !stop.load(Ordering::Relaxed) && !abandon.load(Ordering::Relaxed);
                    while going() && taken.load(Ordering::Relaxed) < count {
                        if index >= permits.load(Ordering::Relaxed) {
                            std::thread::sleep(TICK);
                            continue;
                        }
                        let next = lock(queue).next();
                        let Some((i, job)) = next else { break };
                        taken.fetch_add(1, Ordering::Relaxed);
                        let started = Instant::now();
                        let Some(trained) = unit::train(records, job, batch, steps, &going) else { break };
                        if let Some(slot) = lock(results).get_mut(i) {
                            *slot = Some(trained);
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                        // Rest for the share of the time the user keeps for other things.
                        let mut rest = started.elapsed() * (100 - percent) / percent;
                        while going() && !rest.is_zero() {
                            let nap = rest.min(TICK);
                            std::thread::sleep(nap);
                            rest -= nap;
                        }
                    }
                    left.fetch_sub(1, Ordering::Relaxed);
                });
            }
            let mut idle_since = None;
            while left.load(Ordering::Relaxed) > 0 {
                let allowed = self.allowance();
                permits.store(allowed.cpu_threads, Ordering::Relaxed);
                if allowed.cpu_threads == 0 {
                    self.show(State::Paused, allowed.reason.unwrap_or_else(|| "the processor is busy".into()));
                    if idle_since.get_or_insert_with(Instant::now).elapsed() > GIVE_UP {
                        abandon.store(true, Ordering::Relaxed);
                    }
                } else {
                    idle_since = None;
                    self.show(
                        State::Computing,
                        format!("computing on {} processor thread(s)", allowed.cpu_threads.min(workers)),
                    );
                }
                self.progress(done.load(Ordering::Relaxed));
                std::thread::sleep(TICK);
            }
        });
        if self.stopped() || abandon.load(Ordering::Relaxed) {
            return None;
        }
        results.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().collect()
    }

    /// Computes the candidates on the graphics card, pausing while it mines. `Err` is a failure of the card.
    fn compute_gpu(
        &mut self,
        records: &Records,
        jobs: &[Job],
        batch: u32,
        steps: u32,
    ) -> Result<Option<Vec<Trained>>, String> {
        let Some(mut card) = self.gpu.take() else { return Err("no graphics card".into()) };
        let percent = self.settings.gpu_percent.clamp(10, 100);
        let result = card.run(records, jobs, batch, steps, &mut |took| {
            self.sleep(took * (100 - percent) / percent);
            let since = Instant::now();
            loop {
                if self.stopped() {
                    return false;
                }
                let allowed = allowance(&self.settings, &(self.shared.host)(), self.shared.cores, true);
                if allowed.gpu {
                    self.show(State::Computing, "computing on the graphics card");
                    return true;
                }
                self.show(State::Paused, "the graphics card is kept for something else");
                if since.elapsed() > GIVE_UP {
                    return false;
                }
                self.sleep(Duration::from_secs(1));
            }
        });
        self.gpu = Some(card);
        result
    }

    /// One unit from the request to the verdict.
    fn unit(&mut self, device: &str, on_gpu: bool) -> Result<(), HubError> {
        let registered = self.identity(device, on_gpu)?;
        let identity = &registered.identity;
        let miner = identity.miner_bytes()?;
        let task = self.hub.task(identity)?;
        let records = self.records(&task)?;
        task.unit.check(records.dim, registered.max_candidates).map_err(HubError::Invalid)?;
        {
            let mut s = lock(&self.shared.status);
            if self.stopped() {
                return Ok(());
            }
            *s = Status {
                state: State::Computing,
                detail: format!("computing on the {device}"),
                task: Some(task.name.clone()),
                domain: Some(task.domain.clone()),
                purpose: Some(task.purpose.clone()),
                device: Some(device.to_owned()),
                done: 0,
                count: task.unit.count,
            };
        }
        let started = Instant::now();
        let seed = task.unit.seed(&records.sha256, &miner);
        let jobs: Vec<Job> = (0..task.unit.count).map(|j| unit::derive(records.dim, &task.unit, &seed, j)).collect();
        let trained = if on_gpu {
            match self.compute_gpu(&records, &jobs, task.unit.batch, task.unit.steps) {
                Ok(t) => t,
                Err(e) => {
                    // A card that fails is left alone for the rest of this run; the processor goes on.
                    self.gpu = None;
                    self.show(State::Waiting, e);
                    return Ok(());
                }
            }
        } else {
            self.compute_cpu(&records, jobs, task.unit.batch, task.unit.steps)
        };
        let Some(trained) = trained else { return Ok(()) };
        // The card reports nothing while it computes: without this the screen keeps showing 0 candidates after the unit.
        self.progress(task.unit.count);
        let commitment = Commitment::new(&seed, trained).ok_or_else(|| HubError::Invalid("empty unit".into()))?;
        let seconds = started.elapsed().as_secs();
        let asked = self.hub.submit(identity, &task.unit, &commitment)?;
        let verdict = self.hub.open(identity, &commitment, &asked)?;
        self.units += 1;
        let entry = Entry {
            unix: now(),
            task: task.name.clone(),
            domain: task.domain.clone(),
            device: device.to_owned(),
            candidates: task.unit.count,
            verdict: verdict.clone(),
            seconds,
        };
        self.history(|h| h.add(entry, &task.purpose));
        let detail = if verdict == "ok" { "unit accepted".to_owned() } else { format!("unit not accepted: {verdict}") };
        self.show(State::Waiting, detail);
        if self.units % ASK_HISTORY_EVERY == 1 {
            let measured = self.hub.history(identity)?;
            // The figures for everybody are a courtesy: a hub without them still gives units.
            let collective = self.hub.collective().ok();
            self.history(|h| {
                h.measured.insert(device.to_owned(), measured);
                h.collective = collective.or_else(|| h.collective.take());
            });
        }
        Ok(())
    }

    fn main(mut self) {
        lower_this_thread();
        if self.settings.gpu {
            self.gpu = Gpu::open().ok();
        }
        let mut pause = Duration::from_secs(5);
        while !self.stopped() {
            let allowed = self.allowance();
            if let Some(why) = allowed.reason {
                self.show(State::Paused, why);
                self.sleep(Duration::from_secs(2));
                continue;
            }
            if self.network_left() < EXCHANGE_BYTES {
                self.show(State::Paused, "the daily network limit is reached: work resumes tomorrow (UTC)");
                self.sleep(Duration::from_secs(60));
                continue;
            }
            let on_gpu = allowed.gpu;
            let device = if on_gpu { "graphics card" } else { "processor" };
            let result = self.unit(device, on_gpu);
            self.count_traffic();
            let wait = match result {
                Ok(()) => {
                    pause = Duration::from_secs(5);
                    Duration::from_millis(500)
                }
                Err(HubError::UnknownIdentity) => {
                    self.drop_identity(device);
                    Duration::from_secs(2)
                }
                Err(HubError::Refused(code)) => match code.as_str() {
                    "round_done" => {
                        self.show(State::Waiting, "this round's unit is done: waiting for the next round");
                        Duration::from_secs(5)
                    }
                    "nothing_to_compute" => {
                        self.show(State::Waiting, "the server has nothing to compute for this computer");
                        Duration::from_secs(120)
                    }
                    NETWORK_LIMIT => {
                        self.show(
                            State::Paused,
                            "the next data file does not fit in what is left of the daily network limit (UTC day)",
                        );
                        Duration::from_secs(600)
                    }
                    "banned" => {
                        self.show(
                            State::Stopped,
                            "the server refused results of this computer twice and takes no more",
                        );
                        return;
                    }
                    "no_unit" | "no_challenge" => Duration::from_secs(5),
                    _ => {
                        self.show(State::Waiting, format!("the server refused: {code}"));
                        Duration::from_secs(60)
                    }
                },
                Err(e) => {
                    // Unreachable, suspended, or an answer this program does not accept: wait longer each time.
                    if matches!(e, HubError::Suspended(_)) {
                        pause = pause.max(Duration::from_secs(60));
                    }
                    self.show(State::Unreachable, format!("{e}. Mining is not affected."));
                    let wait = pause;
                    pause = (pause * 2).min(Duration::from_secs(600));
                    wait
                }
            };
            self.sleep(wait);
        }
    }
}

/// Starts a run on its own thread; setting `stop` ends it within a fraction of a second of computing (an exchange with the server
/// under way ends first, without writing anything).
pub(crate) fn start(shared: &Arc<Shared>, settings: Settings) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let status = |state, detail: String| *lock(&shared.status) = Status { state, detail, ..Status::default() };
    status(State::Connecting, "connecting to the science server".into());
    match Hub::new(settings.hub(), shared.ca.as_deref()) {
        Ok(hub) => {
            let run = Run { shared: Arc::clone(shared), stop: Arc::clone(&stop), settings, hub, gpu: None, units: 0 };
            if let Err(e) = std::thread::Builder::new().name("science".into()).spawn(move || run.main()) {
                status(State::Stopped, e.to_string());
            }
        }
        Err(e) => status(State::Stopped, e),
    }
    stop
}
