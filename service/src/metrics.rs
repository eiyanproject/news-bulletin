//! Prometheus text exposition, hand-written (no registry crate): RED series per
//! route, build info, and the job gauges read from the database.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;

use crate::store::{JobStats, JOB_STATUSES};

const BUCKETS: [f64; 11] = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const COMMIT: &str = env!("NEWS_BULLETIN_BUILD_COMMIT");

#[derive(Default)]
struct Duration {
    buckets: [u64; BUCKETS.len()],
    count: u64,
    sum: f64,
}

#[derive(Default)]
struct Inner {
    /// (method, route, status) -> requests
    requests: BTreeMap<(String, String, u16), u64>,
    /// (method, route) -> 5xx responses
    errors: BTreeMap<(String, String), u64>,
    durations: BTreeMap<(String, String), Duration>,
}

/// Route labels are the matched route pattern (or "unmatched"), never the raw
/// path, so label cardinality stays bounded.
#[derive(Default)]
pub struct Metrics {
    inner: Mutex<Inner>,
}

impl Metrics {
    pub fn record(&self, method: &str, route: &str, status: u16, seconds: f64) {
        let method = if METHODS.contains(&method) { method } else { "OTHER" };
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let key = (method.to_string(), route.to_string());
        *g.requests.entry((key.0.clone(), key.1.clone(), status)).or_default() += 1;
        if status >= 500 {
            *g.errors.entry(key.clone()).or_default() += 1;
        }
        let d = g.durations.entry(key).or_default();
        d.count += 1;
        d.sum += seconds;
        for (i, le) in BUCKETS.iter().enumerate() {
            if seconds <= *le {
                d.buckets[i] += 1;
            }
        }
    }

    /// `jobs` is None when the database could not be read; the job series are
    /// then left out and `news_bulletin_job_metrics_up` is 0.
    pub fn render(&self, jobs: Option<&JobStats>) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "# HELP news_bulletin_up The service is running.\n# TYPE news_bulletin_up gauge\nnews_bulletin_up 1");
        let _ = writeln!(o, "# HELP news_bulletin_build_info Build version and commit (value is always 1).\n# TYPE news_bulletin_build_info gauge");
        let _ = writeln!(o, "news_bulletin_build_info{{version=\"{}\",commit=\"{}\"}} 1", esc(VERSION), esc(COMMIT));

        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(o, "# HELP news_bulletin_http_requests_total HTTP requests by method, route and status.\n# TYPE news_bulletin_http_requests_total counter");
        for ((m, r, s), n) in &g.requests {
            let _ = writeln!(o, "news_bulletin_http_requests_total{{method=\"{m}\",route=\"{}\",status=\"{s}\"}} {n}", esc(r));
        }
        let _ = writeln!(o, "# HELP news_bulletin_http_request_errors_total HTTP responses with a 5xx status.\n# TYPE news_bulletin_http_request_errors_total counter");
        for ((m, r), n) in &g.errors {
            let _ = writeln!(o, "news_bulletin_http_request_errors_total{{method=\"{m}\",route=\"{}\"}} {n}", esc(r));
        }
        let _ = writeln!(o, "# HELP news_bulletin_http_request_duration_seconds HTTP request duration.\n# TYPE news_bulletin_http_request_duration_seconds histogram");
        for ((m, r), d) in &g.durations {
            let r = esc(r);
            for (i, le) in BUCKETS.iter().enumerate() {
                let _ = writeln!(o, "news_bulletin_http_request_duration_seconds_bucket{{method=\"{m}\",route=\"{r}\",le=\"{le}\"}} {}", d.buckets[i]);
            }
            let _ = writeln!(o, "news_bulletin_http_request_duration_seconds_bucket{{method=\"{m}\",route=\"{r}\",le=\"+Inf\"}} {}", d.count);
            let _ = writeln!(o, "news_bulletin_http_request_duration_seconds_sum{{method=\"{m}\",route=\"{r}\"}} {}", d.sum);
            let _ = writeln!(o, "news_bulletin_http_request_duration_seconds_count{{method=\"{m}\",route=\"{r}\"}} {}", d.count);
        }
        drop(g);

        let _ = writeln!(o, "# HELP news_bulletin_job_metrics_up 1 if the job gauges could be read from the database.\n# TYPE news_bulletin_job_metrics_up gauge\nnews_bulletin_job_metrics_up {}", u8::from(jobs.is_some()));
        if let Some(j) = jobs {
            let _ = writeln!(o, "# HELP news_bulletin_jobs Jobs by status.\n# TYPE news_bulletin_jobs gauge");
            for st in JOB_STATUSES {
                let n = j.by_status.iter().find(|(s, _)| s == st).map_or(0, |(_, n)| *n);
                let _ = writeln!(o, "news_bulletin_jobs{{status=\"{st}\"}} {n}");
            }
            let _ = writeln!(o, "# HELP news_bulletin_source_last_success_timestamp_seconds Unix time of the last succeeded job per source (absent if never).\n# TYPE news_bulletin_source_last_success_timestamp_seconds gauge");
            for s in &j.sources {
                if let Some(t) = s.last_success {
                    let _ = writeln!(o, "news_bulletin_source_last_success_timestamp_seconds{{source=\"{}\"}} {t}", esc(&s.source));
                }
            }
            let _ = writeln!(o, "# HELP news_bulletin_source_consecutive_failures Failed jobs since the last success, per source.\n# TYPE news_bulletin_source_consecutive_failures gauge");
            for s in &j.sources {
                let _ = writeln!(o, "news_bulletin_source_consecutive_failures{{source=\"{}\"}} {}", esc(&s.source), s.consecutive_failures);
            }
        }
        o
    }
}

/// Escape a label value per the exposition format.
fn esc(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}
