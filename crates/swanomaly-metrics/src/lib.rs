//! # swanomaly-metrics
//!
//! Minimal Prometheus metrics for Swanomaly services (`deploy/monitoring/MISSING-METRICS.md`): counters,
//! gauges and histograms on atomics, rendered in the Prometheus text exposition format 0.0.4.
//! Integer arithmetic only (the workspace denies floating point): durations are recorded in
//! milliseconds and rendered in seconds with three decimals.
//!
//! Master brief rule 2: label values must be infrastructure or public chain facts only. Callers
//! pass static label sets; this crate never accepts free-form label values at record time.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

/// A monotonically increasing counter.
#[derive(Debug, Default)]
pub struct Counter(AtomicU64);

impl Counter {
    /// Adds one.
    pub fn inc(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    /// Adds `n`.
    pub fn add(&self, n: u64) {
        self.0.fetch_add(n, Ordering::Relaxed);
    }
    /// Current value.
    #[must_use]
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A value that goes up and down.
#[derive(Debug, Default)]
pub struct Gauge(AtomicI64);

impl Gauge {
    /// Sets the value.
    pub fn set(&self, v: i64) {
        self.0.store(v, Ordering::Relaxed);
    }
    /// Current value.
    #[must_use]
    pub fn get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A histogram of durations in milliseconds with fixed upper bounds (cumulative buckets).
#[derive(Debug)]
pub struct Histogram {
    bounds_ms: &'static [u64],
    buckets: Vec<AtomicU64>,
    sum_ms: AtomicU64,
    count: AtomicU64,
}

/// Default latency buckets: 5 ms to 300 s, covering the certification SLOs (5 / 15 / 60 s blocks,
/// 60 / 120 / 300 s shares).
pub const LATENCY_BUCKETS_MS: &[u64] =
    &[5, 10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000];

impl Histogram {
    /// A histogram with the given upper bounds in milliseconds (strictly increasing).
    #[must_use]
    pub fn new(bounds_ms: &'static [u64]) -> Histogram {
        Histogram {
            bounds_ms,
            buckets: bounds_ms.iter().map(|_| AtomicU64::new(0)).collect(),
            sum_ms: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }
    /// Records one observation.
    pub fn observe_ms(&self, ms: u64) {
        for (bound, bucket) in self.bounds_ms.iter().zip(&self.buckets) {
            if ms <= *bound {
                bucket.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.sum_ms.fetch_add(ms, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
    }
    /// Observations so far.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }
}

/// Milliseconds as seconds with three decimals, without floating point.
fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1_000, ms % 1_000)
}

/// Escapes a label value (backslash, double quote, newline) as the text format requires.
fn escape(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn labels(pairs: &[(&str, &str)], extra: Option<(&str, &str)>) -> String {
    let mut all: Vec<String> = pairs.iter().map(|(k, v)| format!("{k}=\"{}\"", escape(v))).collect();
    if let Some((k, v)) = extra {
        all.push(format!("{k}=\"{v}\""));
    }
    if all.is_empty() { String::new() } else { format!("{{{}}}", all.join(",")) }
}

/// Builds one exposition document. Families must be written whole, in any order.
#[derive(Debug, Default)]
pub struct Exposition {
    out: String,
}

impl Exposition {
    /// An empty document.
    #[must_use]
    pub fn new() -> Exposition {
        Exposition::default()
    }

    fn header(&mut self, name: &str, help: &str, kind: &str) {
        let _ = writeln!(self.out, "# HELP {name} {help}");
        let _ = writeln!(self.out, "# TYPE {name} {kind}");
    }

    /// A counter family: one sample per label set.
    pub fn counter(&mut self, name: &str, help: &str, samples: &[(&[(&str, &str)], u64)]) {
        self.header(name, help, "counter");
        for (l, v) in samples {
            let _ = writeln!(self.out, "{name}{} {v}", labels(l, None));
        }
    }

    /// A gauge family: one sample per label set.
    pub fn gauge(&mut self, name: &str, help: &str, samples: &[(&[(&str, &str)], i64)]) {
        self.header(name, help, "gauge");
        for (l, v) in samples {
            let _ = writeln!(self.out, "{name}{} {v}", labels(l, None));
        }
    }

    /// A histogram family in seconds (`name` should end in `_seconds`).
    pub fn histogram(&mut self, name: &str, help: &str, samples: &[(&[(&str, &str)], &Histogram)]) {
        self.header(name, help, "histogram");
        for (l, h) in samples {
            for (bound, bucket) in h.bounds_ms.iter().zip(&h.buckets) {
                let le = seconds(*bound);
                let _ = writeln!(
                    self.out,
                    "{name}_bucket{} {}",
                    labels(l, Some(("le", &le))),
                    bucket.load(Ordering::Relaxed)
                );
            }
            let count = h.count.load(Ordering::Relaxed);
            let _ = writeln!(self.out, "{name}_bucket{} {count}", labels(l, Some(("le", "+Inf"))));
            let _ = writeln!(self.out, "{name}_sum{} {}", labels(l, None), seconds(h.sum_ms.load(Ordering::Relaxed)));
            let _ = writeln!(self.out, "{name}_count{} {count}", labels(l, None));
        }
    }

    /// The finished document.
    #[must_use]
    pub fn finish(self) -> String {
        self.out
    }
}

/// Content type of the text exposition format.
pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_text_format() {
        let c = Counter::default();
        c.inc();
        c.add(2);
        let g = Gauge::default();
        g.set(-4);
        let h = Histogram::new(&[100, 1_000]);
        h.observe_ms(50);
        h.observe_ms(700);
        h.observe_ms(5_000);
        let mut e = Exposition::new();
        e.counter("swanomaly_test_total", "A counter.", &[(&[("kind", "extended")], c.get())]);
        e.gauge("swanomaly_test_gauge", "A gauge.", &[(&[], g.get())]);
        e.histogram("swanomaly_test_seconds", "A histogram.", &[(&[("class", "S")], &h)]);
        let text = e.finish();
        let expected = "\
# HELP swanomaly_test_total A counter.
# TYPE swanomaly_test_total counter
swanomaly_test_total{kind=\"extended\"} 3
# HELP swanomaly_test_gauge A gauge.
# TYPE swanomaly_test_gauge gauge
swanomaly_test_gauge -4
# HELP swanomaly_test_seconds A histogram.
# TYPE swanomaly_test_seconds histogram
swanomaly_test_seconds_bucket{class=\"S\",le=\"0.100\"} 1
swanomaly_test_seconds_bucket{class=\"S\",le=\"1.000\"} 2
swanomaly_test_seconds_bucket{class=\"S\",le=\"+Inf\"} 3
swanomaly_test_seconds_sum{class=\"S\"} 5.750
swanomaly_test_seconds_count{class=\"S\"} 3
";
        assert_eq!(text, expected);
    }

    #[test]
    fn label_values_are_escaped() {
        let mut e = Exposition::new();
        e.gauge("g", "h", &[(&[("v", "a\"b\\c\nd")], 1)]);
        assert!(e.finish().contains("g{v=\"a\\\"b\\\\c\\nd\"} 1"));
    }
}
