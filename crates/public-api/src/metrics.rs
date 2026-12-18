//! Prometheus metrics of the public API (`deploy/monitoring/MISSING-METRICS.md`, public zone):
//! requests by route template and status class, rate-limited requests, request latency, and live
//! WebSocket clients. Route labels are the fixed templates of [`crate::ROUTES`] (never a raw path,
//! so no address, hash or query ever becomes a label); master brief rule 2.

use std::sync::atomic::{AtomicI64, Ordering};

use swanomaly_metrics::{Counter, Exposition, Histogram, LATENCY_BUCKETS_MS};

/// Status classes counted per route.
const CLASSES: [&str; 3] = ["2xx", "4xx", "5xx"];

/// Counters updated by the API.
#[derive(Debug)]
pub struct ApiMetrics {
    requests: Vec<[Counter; 3]>,
    unmatched: Counter,
    rate_limited: Counter,
    latency: Histogram,
    ws_clients: AtomicI64,
}

impl Default for ApiMetrics {
    fn default() -> ApiMetrics {
        ApiMetrics {
            requests: crate::ROUTES.iter().map(|_| Default::default()).collect(),
            unmatched: Counter::default(),
            rate_limited: Counter::default(),
            latency: Histogram::new(LATENCY_BUCKETS_MS),
            ws_clients: AtomicI64::new(0),
        }
    }
}

impl ApiMetrics {
    /// Records one served request: its route template (if it matched one), status and latency.
    pub fn record(&self, method: &str, template: Option<&str>, status: u16, elapsed_ms: u64) {
        let class = match status {
            200..=399 => 0,
            400..=499 => 1,
            _ => 2,
        };
        let route =
            template.and_then(|t| crate::ROUTES.iter().position(|(m, p)| m.eq_ignore_ascii_case(method) && *p == t));
        match route.and_then(|i| self.requests.get(i)).and_then(|c| c.get(class)) {
            Some(c) => c.inc(),
            None => self.unmatched.inc(),
        }
        self.latency.observe_ms(elapsed_ms);
    }

    /// Records a request refused by the per-IP rate limit.
    pub fn rate_limited(&self) {
        self.rate_limited.inc();
    }

    /// A WebSocket client connected (+1) or left (−1).
    pub fn ws_client(&self, delta: i64) {
        self.ws_clients.fetch_add(delta, Ordering::Relaxed);
    }

    /// The exposition document.
    #[must_use]
    pub fn render(&self) -> String {
        let mut samples: Vec<(Vec<(&str, &str)>, u64)> = Vec::new();
        for ((method, path), counters) in crate::ROUTES.iter().zip(&self.requests) {
            for (class, c) in CLASSES.iter().zip(counters) {
                samples.push((vec![("method", method), ("route", path), ("class", class)], c.get()));
            }
        }
        let borrowed: Vec<(&[(&str, &str)], u64)> = samples.iter().map(|(l, v)| (l.as_slice(), *v)).collect();
        let mut e = Exposition::new();
        e.counter("swanomaly_api_requests_total", "Requests served, by route template and status class.", &borrowed);
        e.counter(
            "swanomaly_api_unmatched_requests_total",
            "Requests that matched no route.",
            &[(&[], self.unmatched.get())],
        );
        e.counter(
            "swanomaly_api_rate_limited_total",
            "Requests refused by the per-IP rate limit.",
            &[(&[], self.rate_limited.get())],
        );
        e.histogram("swanomaly_api_request_seconds", "Request latency.", &[(&[], &self.latency)]);
        e.gauge(
            "swanomaly_api_ws_clients",
            "Live WebSocket stream clients.",
            &[(&[], self.ws_clients.load(Ordering::Relaxed))],
        );
        e.finish()
    }
}
