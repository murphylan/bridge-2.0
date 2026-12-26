use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::System;
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSample {
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub used_memory_bytes: u64,
    pub total_memory_bytes: u64,
    pub sampled_at_ms: i64,
    pub scope: String,
}
pub struct SystemSampler {
    inner: Mutex<(System, Option<Instant>, Option<SystemSample>)>,
}
impl SystemSampler {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new((System::new(), None, None)),
        }
    }
    pub fn sample(&self) -> SystemSample {
        let mut g = self.inner.lock().unwrap();
        if let (Some(at), Some(s)) = (g.1, &g.2) {
            if at.elapsed() < Duration::from_secs(5) {
                return s.clone();
            }
        }
        let first = g.1.is_none();
        g.0.refresh_cpu_usage();
        g.0.refresh_memory();
        let cpu = if first {
            None
        } else {
            let v = g.0.global_cpu_usage() as f64;
            if v.is_finite() && (0.0..=100.0).contains(&v) {
                Some(v)
            } else {
                None
            }
        };
        let total = g.0.total_memory();
        let used = g.0.used_memory();
        let mem = if total > 0 && used <= total {
            Some(100.0 * used as f64 / total as f64)
        } else {
            None
        };
        let s = SystemSample {
            cpu_pct: cpu,
            mem_pct: mem,
            used_memory_bytes: used,
            total_memory_bytes: total,
            sampled_at_ms: crate::telemetry::now_ms(),
            scope: "host-global".into(),
        };
        g.1 = Some(Instant::now());
        g.2 = Some(s.clone());
        s
    }
}
