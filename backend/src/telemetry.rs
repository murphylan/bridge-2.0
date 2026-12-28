use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub seq: u64,
    pub kind: String,
    pub source: String,
    pub target: Option<String>,
    pub correlation_id: Option<String>,
    pub at_ms: i64,
    pub reason_code: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub id: String,
    pub target: String,
    pub kind: String,
    pub state: String,
    pub preview: String,
    pub at_ms: i64,
    pub reason_code: Option<String>,
}
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub published: u64,
    pub attempts: u64,
    pub delivered: u64,
    pub failed: u64,
    pub unknown: u64,
    pub parked: u64,
    pub ack: u64,
    pub patrol_rounds: u64,
    pub patrol_ok: u64,
    pub patrol_fail: u64,
    // 0116: real consecutive read failures, maintained on each real
    // read result. None until first classified result (unavailable,
    // never shown as 0); Busy/unknown leave it unchanged.
    pub consecutive_read_fail: Option<u64>,
    // Current classified read state: ok|busy|unknown|failure.
    // When unknown, consecutive count is retained, not incremented,
    // and the drawer must say so.
    pub last_read_state: Option<String>,
    pub last_read_reason: Option<String>,
    pub last_read_fail_reason: Option<String>,
    pub last_read_fail_at_ms: Option<i64>,
    pub publish_fail: u64,
    pub pending: Option<u64>,
    pub ack_pending: Option<u64>,
    pub channel_at_ms: Option<i64>,
    pub channel_ok: Option<bool>,
    pub agent_valid: Option<bool>,
    pub last_observed_ms: Option<i64>,
    pub last_changed_ms: Option<i64>,
}
struct Inner {
    seq: u64,
    events: VecDeque<Event>,
    recent: VecDeque<Recent>,
    counts: HashMap<String, Counts>,
    nudge_attempts: u64,
    nudge_delivered: u64,
    alerts: HashMap<String, String>,
}
pub struct Telemetry {
    pub epoch: String,
    pub started_at_ms: i64,
    inner: Mutex<Inner>,
}
impl Telemetry {
    pub fn new() -> Arc<Self> {
        let started = now_ms();
        Arc::new(Self {
            epoch: format!("{}-{}", started, std::process::id()),
            started_at_ms: started,
            inner: Mutex::new(Inner {
                seq: 0,
                events: VecDeque::new(),
                recent: VecDeque::new(),
                counts: HashMap::new(),
                nudge_attempts: 0,
                nudge_delivered: 0,
                alerts: HashMap::new(),
            }),
        })
    }
    pub fn record(
        &self,
        kind: &str,
        source: &str,
        target: Option<&str>,
        corr: Option<&str>,
        reason: Option<&str>,
    ) {
        if let Ok(mut g) = self.inner.lock() {
            g.seq += 1;
            let seq = g.seq;
            if let Some(t) = target {
                let c = g.counts.entry(t.to_string()).or_default();
                match kind {
                    "published" => c.published += 1,
                    "attempt" => c.attempts += 1,
                    "delivered" => c.delivered += 1,
                    "failed" => c.failed += 1,
                    "unknown" => c.unknown += 1,
                    "parked" => c.parked += 1,
                    "ack" => c.ack += 1,
                    "patrol_ok" => {
                        c.patrol_rounds += 1;
                        c.patrol_ok += 1;
                        c.consecutive_read_fail = Some(0);
                        c.last_read_state = Some("ok".into());
                        c.last_read_reason = None;
                        c.last_observed_ms = Some(now_ms());
                        c.agent_valid = Some(true);
                    }
                    "patrol_fail" => {
                        c.patrol_rounds += 1;
                        c.patrol_fail += 1;
                        c.consecutive_read_fail =
                            Some(c.consecutive_read_fail.unwrap_or(0) + 1);
                        c.last_read_fail_reason =
                            Some(reason.unwrap_or("read_failed").to_string());
                        c.last_read_fail_at_ms = Some(now_ms());
                        c.last_read_state = Some("failure".into());
                        c.last_read_reason = c.last_read_fail_reason.clone();
                        c.agent_valid = Some(false);
                    }
                    // Normal Busy / unclassified pending read: a real
                    // round, but neither success nor failure; the
                    // consecutive count is left unchanged.
                    "patrol_busy" | "patrol_unknown" => {
                        c.patrol_rounds += 1;
                        c.agent_valid = Some(false);
                        c.last_read_state = Some(
                            if kind == "patrol_busy" { "busy" }
                            else { "unknown" }.into());
                        c.last_read_reason =
                            reason.map(|r| r.to_string());
                    }
                    "publish_fail" => c.publish_fail += 1,
                    _ => {}
                }
            }
            if kind == "nudge_attempt" {
                g.nudge_attempts += 1;
            }
            if kind == "nudge_delivered" {
                g.nudge_delivered += 1;
            }
            if kind == "patrol_ok" { g.alerts.remove(&format!("patrol_fail:{}", target.unwrap_or(""))); }
            if kind == "draft_blocked" { g.alerts.insert(format!("draft_blocked:{}", target.unwrap_or("")), "draft_blocked".into()); } if kind == "delivered" { g.alerts.remove(&format!("draft_blocked:{}", target.unwrap_or(""))); } if kind == "delivered" || kind == "parked" { g.alerts.remove(&format!("unknown:{}", target.unwrap_or(""))); }
            if kind == "nudge_delivered" || kind == "nudge_parked" { g.alerts.remove(&format!("nudge_unknown:{}", target.unwrap_or(""))); }
            if kind == "published" { g.alerts.remove(&format!("publish_fail:{}", target.unwrap_or(""))); }
            if kind == "capture_recovered" { g.alerts.remove(&format!("capture_unknown:{}", target.unwrap_or(""))); }
            if kind == "capture_aligned" { g.alerts.remove(&format!("capture_gap:{}", target.unwrap_or(""))); }
            if matches!(kind, "unknown" | "parked" | "nudge_unknown" | "nudge_parked" | "patrol_fail" | "publish_fail" | "capture_unknown" | "capture_gap") {
                g.alerts.insert(
                    format!("{}:{}", kind, target.unwrap_or("")),
                    reason.unwrap_or(kind).to_string(),
                );
            }
            g.events.push_back(Event {
                seq,
                kind: kind.into(),
                source: source.into(),
                target: target.map(|s| s.into()),
                correlation_id: corr.map(|s| s.into()),
                at_ms: now_ms(),
                reason_code: reason.map(|s| s.into()),
            });
            while g.events.len() > 128 {
                g.events.pop_front();
            }
        }
    }
    pub fn alert(&self, key: &str, reason: Option<&str>) {
        if let Ok(mut g) = self.inner.lock() {
            match reason { Some(r) => { g.alerts.insert(key.into(), r.into()); } None => { g.alerts.remove(key); } }
        }
    }
    pub fn channel(&self, target: &str, info: Option<(u64, u64)>) {
        if let Ok(mut g) = self.inner.lock() {
            let c = g.counts.entry(target.into()).or_default();
            c.channel_ok = Some(info.is_some());
            match info {
                Some((p, a)) => {
                    c.pending = Some(p);
                    c.ack_pending = Some(a);
                    c.channel_at_ms = Some(now_ms());
                }
                None => {}
            }
            let key = format!("channel:{}", target);
            if info.is_some() { g.alerts.remove(&key); }
            else { g.alerts.insert(key, "consumer_info_unavailable".into()); }
        }
    }
    pub fn agent_snapshot(&self, target: &str, valid: bool, observed: u64, changed: u64) {
        if let Ok(mut g) = self.inner.lock() {
            let c = g.counts.entry(target.into()).or_default();
            c.agent_valid = Some(valid);
            if valid {
                c.last_observed_ms = Some(observed as i64);
                c.last_changed_ms = Some(changed as i64);
            }
        }
    }
    pub fn recent_state(&self, id: &str, state: &str, reason: Option<&str>) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(r) = g.recent.iter_mut().find(|r| r.id == id) {
                r.state = state.into();
                r.reason_code = reason.map(str::to_string);
            }
        }
    }
    pub fn recent_upsert(
        &self,
        id: &str,
        target: &str,
        kind: &str,
        state: &str,
        preview: &str,
        reason: Option<&str>,
    ) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(idx) = g.recent.iter().position(|r| r.id == id) {
                g.recent.remove(idx);
            }
            g.recent.push_front(Recent {
                id: id.into(),
                target: target.into(),
                kind: kind.into(),
                state: state.into(),
                preview: preview.chars().take(500).collect(),
                at_ms: now_ms(),
                reason_code: reason.map(|s| s.into()),
            });
            while g.recent.len() > 10 {
                g.recent.pop_back();
            }
        }
    }
    pub fn snapshot(
        &self,
        after: Option<u64>,
    ) -> (
        u64,
        bool,
        Vec<Event>,
        Vec<Recent>,
        HashMap<String, Counts>,
        u64,
        u64,
        Vec<String>,
    ) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let gap = match after {
            Some(a) => a > g.seq || g.events.front().map(|e| a.saturating_add(1) < e.seq).unwrap_or(false),
            None => false,
        };
        let events = if gap { Vec::new() } else { match after {
            Some(a) => g.events.iter().filter(|e| e.seq > a).cloned().collect(),
            None => Vec::new(),
        }};
        (
            g.seq,
            gap,
            events,
            g.recent.iter().cloned().collect(),
            g.counts.clone(),
            g.nudge_attempts,
            g.nudge_delivered,
            g.alerts.iter().map(|(k, v)| format!("{k}:{v}")).collect(),
        )
    }
}
static GLOBAL: OnceLock<Arc<Telemetry>> = OnceLock::new();
pub fn init(t: Arc<Telemetry>) {
    let _ = GLOBAL.set(t);
}
pub fn global() -> Option<Arc<Telemetry>> {
    GLOBAL.get().cloned()
}
pub fn record(
    kind: &str,
    source: &str,
    target: Option<&str>,
    corr: Option<&str>,
    reason: Option<&str>,
) {
    if let Some(t) = global() {
        t.record(kind, source, target, corr, reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_observation_does_not_replay_or_lose_counts() {
        let t = Telemetry::new();
        for i in 0..140 {
            let id = format!("gpt:{i}");
            t.record("published", "muse", Some("gpt"), Some(&id), None);
            t.recent_upsert(&id, "gpt", "normal", "attempting", "body", None);
        }
        t.recent_state("gpt:139", "delivered", None);
        t.channel("gpt", Some((3, 1)));
        t.channel("gpt", None);
        let (seq, gap, events, recent, counts, _, _, _) = t.snapshot(Some(0));
        assert_eq!(seq, 140);
        assert!(gap && events.is_empty());
        assert_eq!(counts["gpt"].published, 140);
        assert_eq!(counts["gpt"].pending, Some(3));
        assert_eq!(counts["gpt"].channel_ok, Some(false));
        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0].id, "gpt:139");
        assert_eq!(recent[0].state, "delivered");
        t.alert("degraded:factory", Some("factory_open_failed"));
        assert!(t.snapshot(None).7.iter().any(|a| a.contains("factory_open_failed")));
        // 0116: consecutive read failures (valid->0, fail->+1,
        // Busy/unknown unchanged, unknown before first result).
        let t2 = Telemetry::new();
        t2.record("patrol_busy", "patrol", Some("gpt"), None, Some("busy"));
        assert_eq!(t2.snapshot(None).4["gpt"].consecutive_read_fail, None);
        t2.record("patrol_fail", "patrol", Some("gpt"), None, Some("no_window"));
        t2.record("patrol_busy", "patrol", Some("gpt"), None, Some("busy"));
        t2.record("patrol_unknown", "patrol", Some("gpt"), None, Some("read_pending"));
        t2.record("patrol_fail", "patrol", Some("gpt"), None, Some("broken"));
        let c = &t2.snapshot(None).4["gpt"];
        assert_eq!(c.consecutive_read_fail, Some(2));
        assert_eq!(c.last_read_fail_reason.as_deref(), Some("broken"));
        assert!(c.last_read_fail_at_ms.is_some());
        t2.record("patrol_ok", "patrol", Some("gpt"), None, None);
        assert_eq!(t2.snapshot(None).4["gpt"].consecutive_read_fail, Some(0));
        // Executed-read timeout counts once; following pending
        // cycles (no new read) must not re-count; success resets.
        let t3 = Telemetry::new();
        t3.record("patrol_fail", "patrol", Some("gpt"), None,
                  Some("read_timeout"));
        assert_eq!(t3.snapshot(None).4["gpt"].consecutive_read_fail, Some(1));
        assert_eq!(t3.snapshot(None).4["gpt"].last_read_fail_reason.as_deref(),
                   Some("read_timeout"));
        t3.record("patrol_unknown", "patrol", Some("gpt"), None,
                  Some("read_pending"));
        t3.record("patrol_unknown", "patrol", Some("gpt"), None,
                  Some("read_pending"));
        assert_eq!(t3.snapshot(None).4["gpt"].consecutive_read_fail, Some(1));
        t3.record("patrol_ok", "patrol", Some("gpt"), None, None);
        assert_eq!(t3.snapshot(None).4["gpt"].consecutive_read_fail, Some(0));
        // Direction isolation.
        assert!(!t2.snapshot(None).4.contains_key("muse"));
        t.alert("degraded:factory", None);
        assert!(!t.snapshot(None).7.iter().any(|a| a.contains("factory")));
        assert!(t.snapshot(None).2.is_empty());
        assert_eq!(t.snapshot(Some(139)).2[0].seq, 140);
    }
}
