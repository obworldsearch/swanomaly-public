//! CPU side of the off-consensus science hub (`tools/science-hub/`): train and score candidate models with the chain's own integer
//! network. A miner without a GPU computes its units with it, and a hub or node without a GPU uses it to check any result, including
//! one computed on a GPU. Nothing here is used by a node.
//!
//! ```text
//! science_unit <records file> [threads]          jobs on stdin, results on stdout
//! science_unit <records file> <threads> serve    the records are read once; then any number of requests, each a u32 length and
//!                                                the jobs, each answered by a u32 length and the results, until stdin ends
//! ```
//!
//! All integers are little-endian. Records file: `SREC`, u32 inputs, u64 training records, u64 scoring records, then the records, each
//! `inputs` i32 followed by the label as i32 (0 or 1). Jobs: u32 batch, u32 steps, u32 jobs, then per job i64 learning rate, i64 clip,
//! u64 record stream state, u32 hidden units, and the weights as i32. Results, per job: the weights, the state (u64) and the squared
//! error on the scoring records (u64, Q32).

use std::io::{Read, Write};

use swanomaly_mined_train::intagg::clip_l2;
use swanomaly_mined_train::intnet::{Model, ONE, Shape};

struct Records {
    dim: usize,
    train: Vec<(Vec<i32>, bool)>,
    score: Vec<(Vec<i32>, bool)>,
}

struct Job {
    lr: i64,
    clip: i64,
    state: u64,
    model: Model,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (head, rest) = self.0.split_at_checked(N).ok_or("truncated input")?;
        self.0 = rest;
        head.try_into().map_err(|_| "truncated input".to_owned())
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take()?))
    }
}

fn records(bytes: &[u8]) -> Result<Records, String> {
    let mut r = Reader(bytes);
    if &r.take::<4>()? != b"SREC" {
        return Err("not a records file".to_owned());
    }
    let dim = r.u32()? as usize;
    if dim == 0 || dim > Model::MAX_DIM {
        return Err("inputs out of bounds".to_owned());
    }
    let (n_train, n_score) = (r.u64()?, r.u64()?);
    let mut part = |n: u64| -> Result<Vec<(Vec<i32>, bool)>, String> {
        (0..n)
            .map(|_| {
                let x = (0..dim).map(|_| r.i32()).collect::<Result<Vec<_>, _>>()?;
                Ok((x, r.i32()? != 0))
            })
            .collect()
    };
    let train = part(n_train)?;
    let score = part(n_score)?;
    if train.is_empty() {
        return Err("no training record".to_owned());
    }
    Ok(Records { dim, train, score })
}

fn jobs(bytes: &[u8], dim: usize) -> Result<(u32, u32, Vec<Job>), String> {
    let mut r = Reader(bytes);
    let (batch, steps, n) = (r.u32()?, r.u32()?, r.u32()?);
    if batch == 0 || batch > 1_024 || steps > 1 << 20 || n > 1 << 20 {
        return Err("batch, steps or jobs out of bounds".to_owned());
    }
    let mut out = Vec::new();
    for _ in 0..n {
        let (lr, clip, state) = (r.i64()?, r.i64()?, r.u64()?);
        let shape = Shape { dim, hidden: r.u32()? as usize };
        if shape.hidden > Model::MAX_HIDDEN {
            return Err("hidden units out of bounds".to_owned());
        }
        let w = (0..shape.params()).map(|_| r.i32()).collect::<Result<Vec<_>, _>>()?;
        out.push(Job { lr, clip, state, model: Model::from_weights(shape, w).ok_or("bad shape")? });
    }
    if !r.0.is_empty() {
        return Err("trailing bytes".to_owned());
    }
    Ok((batch, steps, out))
}

/// One candidate: `steps` steps of `batch` records drawn by splitmix64, then its squared error on the scoring records.
fn run(data: &Records, mut job: Job, batch: u32, steps: u32) -> (Vec<i32>, u64, u64) {
    let n = data.train.len() as u64;
    let params = job.model.shape().params();
    let mut sum = vec![0i64; params];
    for _ in 0..steps {
        sum.fill(0);
        for _ in 0..batch {
            job.state = job.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = job.state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let (x, y) = &data.train[usize::try_from(z % n).unwrap_or(0)];
            job.model.add_gradient(x, *y, &mut sum);
        }
        let mean: Vec<i64> = sum.iter().map(|s| s / i64::from(batch)).collect();
        job.model.apply_update(&clip_l2(&mean, job.clip), job.lr);
    }
    let sse = data
        .score
        .iter()
        .map(|(x, y)| {
            let e = (job.model.predict(x) - if *y { ONE } else { 0 }).unsigned_abs();
            e * e
        })
        .sum();
    (job.model.weights().to_vec(), job.state, sse)
}

/// The results of one request.
fn answer(data: &Records, input: &[u8], threads: usize) -> Result<Vec<u8>, String> {
    let (batch, steps, jobs) = jobs(input, data.dim)?;
    let count = jobs.len();
    let queue = std::sync::Mutex::new(jobs.into_iter().enumerate());
    let done = std::sync::Mutex::new(Vec::with_capacity(count));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                // The lock is held only while a job is taken, not while it runs.
                let take = || queue.lock().ok().and_then(|mut q| q.next());
                while let Some((i, job)) = take() {
                    let result = run(data, job, batch, steps);
                    if let Ok(mut d) = done.lock() {
                        d.push((i, result));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().map_err(|e| e.to_string())?;
    if done.len() != count {
        return Err("a candidate failed".to_owned());
    }
    done.sort_unstable_by_key(|(i, _)| *i);
    let mut out = Vec::new();
    for (_, (weights, state, sse)) in done {
        for w in weights {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(&state.to_le_bytes());
        out.extend_from_slice(&sse.to_le_bytes());
    }
    Ok(out)
}

fn go() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: science_unit <records file> [threads] [serve]")?;
    let threads = args.next().map_or(Ok(1), |t| t.parse::<usize>().map_err(|e| e.to_string()))?.clamp(1, 64);
    let serve = args.next().is_some_and(|a| a == "serve");
    let data = records(&std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?)?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    if !serve {
        let mut request = Vec::new();
        input.take(1 << 30).read_to_end(&mut request).map_err(|e| e.to_string())?;
        out.write_all(&answer(&data, &request, threads)?).map_err(|e| e.to_string())?;
        return out.flush().map_err(|e| e.to_string());
    }
    loop {
        let mut length = [0u8; 4];
        if input.read_exact(&mut length).is_err() {
            return Ok(()); // no more requests
        }
        let length = u64::from(u32::from_le_bytes(length));
        if length > 1 << 30 {
            return Err("request too long".to_owned());
        }
        let mut request = Vec::new();
        (&mut input).take(length).read_to_end(&mut request).map_err(|e| e.to_string())?;
        let reply = answer(&data, &request, threads)?;
        let size = u32::try_from(reply.len()).map_err(|_| "reply too long".to_owned())?;
        out.write_all(&size.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&reply).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
}

fn main() {
    if let Err(e) = go() {
        eprintln!("science_unit: {e}");
        std::process::exit(1);
    }
}
