//! Records of a simulator task for the science hub, as many as wanted: each comes from a seed of its own, and the seeds of the
//! training, selection and test records never overlap.
//!
//!     science_simdata <table id> <train> <selection> <test> <output prefix>
//!
//! Writes `<prefix>.selection.srec` and `<prefix>.test.srec` (the same training records in both), the files `datasets.py` reads.

use std::io::Write as _;

use swanomaly_mined_train::chain::{TASK_VERSION, example_for_table, task_dim};
use swanomaly_primitives::hash::tagged_hash;

fn records(table: u32, split: u8, count: usize, dim: usize) -> Vec<u8> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let part = count.div_ceil(threads).max(1);
    let indices: Vec<usize> = (0..count).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = indices
            .chunks(part)
            .map(|chunk| {
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len() * (dim + 1) * 4);
                    for &i in chunk {
                        let mut draw = 0u32;
                        // A run that does not complete is replaced by the next seed of the same record.
                        let (features, positive) = loop {
                            let id =
                                [&table.to_le_bytes()[..], &[split], &(i as u64).to_le_bytes(), &draw.to_le_bytes()];
                            if let Some(e) =
                                example_for_table(table, &tagged_hash("swanomaly/science/sim", &id.concat()))
                            {
                                break e;
                            }
                            draw += 1;
                        };
                        for f in features {
                            out.extend_from_slice(&f.to_le_bytes());
                        }
                        out.extend_from_slice(&i32::from(positive).to_le_bytes());
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [table, train, selection, test, prefix] = args.as_slice() else {
        return Err(std::io::Error::other("usage: science_simdata <table> <train> <selection> <test> <prefix>"));
    };
    let number = |s: &str| s.parse::<usize>().map_err(std::io::Error::other);
    let table = u32::try_from(number(table)?).map_err(std::io::Error::other)?;
    let dim = task_dim(table, TASK_VERSION).ok_or_else(|| std::io::Error::other("no simulator task for this table"))?;
    let started = std::time::Instant::now();
    let training = records(table, 0, number(train)?, dim);
    for (split, name, count) in [(1u8, "selection", number(selection)?), (2, "test", number(test)?)] {
        let scored = records(table, split, count, dim);
        let mut file = std::fs::File::create(format!("{prefix}.{name}.srec"))?;
        file.write_all(b"SREC")?;
        file.write_all(&u32::try_from(dim).map_err(std::io::Error::other)?.to_le_bytes())?;
        file.write_all(&(number(train)? as u64).to_le_bytes())?;
        file.write_all(&(count as u64).to_le_bytes())?;
        file.write_all(&training)?;
        file.write_all(&scored)?;
    }
    eprintln!("table {table}: {dim} inputs, done in {:.1} s", started.elapsed().as_secs_f64());
    Ok(())
}
