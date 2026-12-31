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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub attempts: u64,
    pub history: Vec<RecentStep>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentStep {
    pub state: String,
    pub at_ms: i64,
    pub reason_code: Option<String>,
}
pub fn parse_task_id(body: &str) -> Option<String> {
    let first = body.lines().next()?.trim();
    let inner = first.strip_prefix("[taskId=")?.strip_suffix(']')?;
    let valid = inner.starts_with("BRIDGE-2-")
        && inner[9..].len() == 4
        && inner[9..].chars().all(|c| c.is_ascii_digit());
    valid.then(|| inner.to_string())
}
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub published: u64,
    pub discovered: u64,
    pub deduped: u64,
    pub consumed: u64,
    pub patrol_last_ms: Option<u64>,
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
// 0118 read-only status projection: mirrors existing runtime
// state only. No new state machine, timer, ledger or behaviour;
// fields the runtime does not know stay None (shown unknown).
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NudgeStatus {
    pub enabled: Option<bool>,
    pub awaiting: Option<String>,
    pub eligibility: Option<String>,
    pub stage: Option<String>,
    pub idle_since_ms: Option<i64>,
    pub last_outcome: Option<String>,
    pub last_outcome_at_ms: Option<i64>,
    pub last_reason: Option<String>,
    pub stop_reason: Option<String>,
    pub updated_at_ms: Option<i64>,
    // F02: consecutive failed/recoverable nudge outcomes, maintained
    // on each real outcome in runtime (delivered/legal reply -> 0,
    // failed/recoverable -> +1, unknown unchanged). None until the
    // first classified outcome: unavailable, never fabricated.
    pub consecutive_failures: Option<u64>,
}
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStatus {
    pub unclosed: Vec<String>,
    // None = cannot confirm whether recovery is in progress.
    pub recovering: Option<bool>,
    pub last_recovered_key: Option<String>,
    pub last_recovered_at_ms: Option<i64>,
    // Alert removal is not always recovery (Unknown -> Parked is
    // disposition). last_cleared records every removal with its
    // classification: recovered|disposition|unknown.
    // last_recovered_* is set only on genuine recovery evidence.
    pub last_cleared_key: Option<String>,
    pub last_cleared_at_ms: Option<i64>,
    pub last_cleared_kind: Option<String>,
}
struct Inner {
    seq: u64,
    events: VecDeque<Event>,
    recent: VecDeque<Recent>,
    counts: HashMap<String, Counts>,
    failed_ids: std::collections::HashSet<String>,
    consumed_ids: std::collections::HashSet<String>,
    nudge_attempts: u64,
    nudge_delivered: u64,
    alerts: HashMap<String, String>,
    nudge: NudgeStatus,
    last_recovered: Option<(String, i64)>,
    last_cleared: Option<(String, i64, String)>,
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
                failed_ids: std::collections::HashSet::new(),
                consumed_ids: std::collections::HashSet::new(),
                nudge_attempts: 0,
                nudge_delivered: 0,
                alerts: HashMap::new(),
                nudge: NudgeStatus::default(),
                last_recovered: None,
                last_cleared: None,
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
            let alerts_before: std::collections::HashSet<String> =
                g.alerts.keys().cloned().collect();
            g.seq += 1;
            let seq = g.seq;
            // failed = final failed messages, once per id:
            // unknown/parked count once; later delivered uncounts.
            let failed_key = match (target, corr) {
                (Some(t), Some(id)) => Some(format!("{t}:{id}")), _ => None };
            let count_failed = matches!(kind, "unknown" | "parked")
                && failed_key.as_ref().is_some_and(|k| g.failed_ids.insert(k.clone()));
            let uncount_failed = kind == "delivered"
                && failed_key.as_ref().is_some_and(|k| g.failed_ids.remove(k));
            if g.consumed_ids.len() > 10000 { g.consumed_ids.clear(); }
            let consumed_new = kind == "consumed" && failed_key.as_ref().is_some_and(|k| g.consumed_ids.insert(k.clone()));
            if let Some(t) = target {
                let c = g.counts.entry(t.to_string()).or_default();
                match kind {
                    "published" => c.published += 1,
                    "discovered" => c.discovered += 1,
                    "deduped" => c.deduped += 1,
                    "consumed" => { if consumed_new { c.consumed += 1; } }
                    "attempt" => c.attempts += 1,
                    "delivered" => { c.delivered += 1;
                        if uncount_failed { c.failed = c.failed.saturating_sub(1); } }
                    "failed" => {}
                    "unknown" => { c.unknown += 1;
                        if count_failed { c.failed += 1; } }
                    "parked" => { c.parked += 1;
                        if count_failed { c.failed += 1; } }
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
            // Alert removal != recovery: parking an Unknown is
            // disposition, not success. Only genuine progress
            // kinds count as recovered.
            if let Some(k) = alerts_before.iter()
                .find(|k| !g.alerts.contains_key(*k)) {
                let cleared_kind = match kind {
                    "parked" | "nudge_parked" => "disposition",
                    "delivered" | "nudge_delivered" | "patrol_ok"
                    | "capture_recovered" | "capture_aligned"
                    | "published" => "recovered",
                    _ => "unknown",
                };
                g.last_cleared =
                    Some((k.clone(), now_ms(), cleared_kind.into()));
                if cleared_kind == "recovered" {
                    g.last_recovered = Some((k.clone(), now_ms()));
                }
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
            match reason { Some(r) => { g.alerts.insert(key.into(), r.into()); } None => {
                if g.alerts.remove(key).is_some() {
                    // Generic clear: cause unknown, not recovery.
                    g.last_cleared = Some((key.to_string(), now_ms(),
                        "unknown".into()));
                }
            } }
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
            if info.is_some() && g.alerts.remove(&key).is_some() {
                g.last_cleared = Some((key.clone(), now_ms(),
                    "recovered".into()));
                g.last_recovered = Some((key.clone(), now_ms()));
            }
            else { g.alerts.insert(key, "consumer_info_unavailable".into()); }
        }
    }
    pub fn patrol_ms(&self, target: &str, ms: u64) {
        if let Ok(mut g) = self.inner.lock() {
            g.counts.entry(target.into()).or_default().patrol_last_ms = Some(ms);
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
                r.at_ms = now_ms();
                r.reason_code = reason.map(str::to_string);
                r.history.push(RecentStep { state: state.into(), at_ms: r.at_ms, reason_code: r.reason_code.clone() });
                while r.history.len() > 20 { r.history.remove(0); }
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
            let (mut history, attempts) = match g.recent.iter().position(|r| r.id == id) {
                Some(idx) => { let old = g.recent.remove(idx).unwrap(); (old.history, old.attempts + 1) }
                None => (Vec::new(), 1),
            };
            history.push(RecentStep { state: state.into(), at_ms: now_ms(), reason_code: reason.map(|s| s.into()) });
            while history.len() > 20 { history.remove(0); }
            g.recent.push_front(Recent {
                id: id.into(),
                target: target.into(),
                kind: kind.into(),
                state: state.into(),
                preview: preview.chars().take(500).collect(),
                at_ms: now_ms(),
                reason_code: reason.map(|s| s.into()),
                task_id: parse_task_id(preview),
                attempts,
                history,
            });
            while g.recent.len() > 10 {
                g.recent.pop_back();
            }
        }
    }
    // 0118: runtime mirrors its existing nudge state here at the
    // points it already evaluates/sends; display only.
    pub fn nudge_update(&self, f: impl FnOnce(&mut NudgeStatus)) {
        if let Ok(mut g) = self.inner.lock() {
            f(&mut g.nudge);
            g.nudge.updated_at_ms = Some(now_ms());
        }
    }
    pub fn status_projection(&self) -> (NudgeStatus, RecoveryStatus) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut unclosed: Vec<String> = g.alerts.iter()
            .map(|(k, v)| format!("{k}:{v}")).collect();
        unclosed.sort();
        (g.nudge.clone(), RecoveryStatus {
            recovering: if unclosed.is_empty() { Some(false) } else { None },
            unclosed,
            last_recovered_key: g.last_recovered.as_ref().map(|(k, _)| k.clone()),
            last_recovered_at_ms: g.last_recovered.as_ref().map(|(_, at)| *at),
            last_cleared_key: g.last_cleared.as_ref().map(|(k, _, _)| k.clone()),
            last_cleared_at_ms: g.last_cleared.as_ref().map(|(_, at, _)| *at),
            last_cleared_kind: g.last_cleared.as_ref().map(|(_, _, k)| k.clone()),
        })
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
    fn flow_counts_dedup_consumed() {
        let t = Telemetry::new();
        t.record("discovered","gpt",Some("muse"),Some("gpt:1"),None);
        t.record("deduped","gpt",Some("muse"),Some("gpt:1"),None);
        t.record("consumed","channel",Some("muse"),Some("gpt:1"),None);
        t.record("consumed","channel",Some("muse"),Some("gpt:1"),None);
        let c = t.snapshot(None).4;
        assert_eq!(c["muse"].discovered,1); assert_eq!(c["muse"].deduped,1); assert_eq!(c["muse"].consumed,1);
    }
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
        // 0118 projection: nudge mirror + unclosed/last recovery.
        t.nudge_update(|n| {
            n.enabled = Some(true);
            n.awaiting = Some("gpt".into());
            n.stage = Some("waiting".into());
            n.idle_since_ms = Some(123);
        });
        t.alert("unknown:gpt", Some("echo_missing"));
        let (nudge, recovery) = t.status_projection();
        assert_eq!(nudge.awaiting.as_deref(), Some("gpt"));
        assert_eq!(nudge.idle_since_ms, Some(123));
        assert!(nudge.updated_at_ms.is_some());
        assert!(recovery.unclosed.iter().any(|a| a.starts_with("unknown:gpt")));
        assert_eq!(recovery.recovering, None);
        t.alert("unknown:gpt", None);
        let (_, recovery) = t.status_projection();
        assert!(!recovery.unclosed.iter().any(|a| a.starts_with("unknown:gpt")));
        // Generic alert clear is disposition/unknown, never
        // reported as recovery success.
        assert_eq!(recovery.last_cleared_key.as_deref(),
                   Some("unknown:gpt"));
        assert_eq!(recovery.last_cleared_kind.as_deref(), Some("unknown"));
        assert!(recovery.last_cleared_at_ms.is_some());
        assert_ne!(recovery.last_recovered_key.as_deref(),
                   Some("unknown:gpt"));
        // Parked removal is disposition; delivered is recovery.
        let t4 = Telemetry::new();
        t4.record("unknown", "runtime", Some("gpt"), None, Some("echo"));
        t4.record("parked", "runtime", Some("gpt"), None, None);
        let (_, r4) = t4.status_projection();
        assert_eq!(r4.last_cleared_kind.as_deref(), Some("disposition"));
        assert!(r4.last_recovered_key.is_none());
        t4.record("unknown", "runtime", Some("gpt"), None, Some("echo"));
        t4.record("delivered", "runtime", Some("gpt"), None, None);
        let (_, r4) = t4.status_projection();
        assert_eq!(r4.last_cleared_kind.as_deref(), Some("recovered"));
        assert_eq!(r4.last_recovered_key.as_deref(), Some("unknown:gpt"));
        let t5 = Telemetry::new();
        t5.record("waiting", "runtime", Some("gpt"), Some("gpt:1"), Some("prewrite_code=32"));
        t5.record("unknown", "runtime", Some("gpt"), Some("gpt:1"), None);
        t5.record("parked", "runtime", Some("gpt"), Some("gpt:1"), None);
        assert_eq!(t5.inner.lock().unwrap().counts["gpt"].failed, 1);
        t5.record("unknown", "runtime", Some("gpt"), Some("gpt:2"), None);
        t5.record("delivered", "runtime", Some("gpt"), Some("gpt:2"), None);
        assert_eq!(t5.inner.lock().unwrap().counts["gpt"].failed, 1);
    }
}
