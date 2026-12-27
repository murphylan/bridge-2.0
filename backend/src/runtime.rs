use crate::channel::{Channel, FETCH_BUSY};
use crate::gpt_adapter::{body_fingerprint, confirm_delivery, reconcile_confirm, GptAdapter, RecoverProof, SendOutcome, Turn};
use crate::heartbeat::{Heartbeat, Tick};
use crate::muse_adapter::MuseAdapter;
use crate::patrol::{now_ms, Agent, Patrol, Snapshot};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
/// D01-D05 delivery state (F02-PATROL method spec, 46ac22d).
/// One authoritative state table/file; short critical section
/// serializes candidate construction + atomic replace + memory
/// commit. The lock is never held across NATS or Agent calls.
pub const UNKNOWN_LIMIT_MS: u64 = 30_000;
pub const FAILED_LIMIT: u32 = 3;
#[derive(Clone, Debug, PartialEq)]
enum State {
    Attempting {
        before: Vec<Turn>,
        started_ms: u64,
        /// D07: original session retained Recoverable->Attempting
        /// ->Unknown(->Parked); None only for non-D07 sends.
        session: Option<String>,
    },
    Unknown {
        before: Vec<Turn>,
        first_unknown_ms: u64,
        reason: String,
        session: Option<String>,
    },
    Parked {
        before: Vec<Turn>,
        first_unknown_ms: u64,
        reason: String,
        ack_confirmed: bool,
        session: Option<String>,
    },
    Failed {
        attempts: u32,
        reason: String,
    },
    /// D07: persisted own-write proof; retain intent/FIFO head.
    Recoverable {
        before: Vec<Turn>,
        started_ms: u64,
        session: String,
        message_id: String,
        fingerprint: String,
        reason: String,
    },
    Delivered,
    /// Issue42 G1 frozen marker: a native delete for this exact
    /// target:seq was authorized and may be unresolved. Independent
    /// of delivery meaning; never Delivered/Parked, never ACKed as
    /// delivered. Stream identity prevents reuse on a rebuilt stream.
    ClearIntent {
        stream: String,
        created: String,
    },
}
#[derive(Debug, PartialEq)]
pub enum DeliverResult {
    Idle,
    Waiting,
    Done,
    Error(String),
}
#[derive(Debug, PartialEq)]
enum FailedKind {
    Wait,
    Unavailable,
    Message,
}
fn classify_failed(reason: &str) -> FailedKind {
    if let Some(code) = reason.strip_prefix("prewrite_code=") {
        return match code {
            "12" | "32" => FailedKind::Wait, "34" => FailedKind::Wait, // draft_blocked: keep FIFO head, retry; bare 35 is never Wait
            "17" | "30" | "33" => FailedKind::Unavailable,
            _ => FailedKind::Message,
        };
    }
    match reason {
        // Only adapter-verified submit_not_taken proof reaches here.
        "submit_not_taken" => FailedKind::Wait,
        "identity" | "read_session" => FailedKind::Unavailable,
        _ => FailedKind::Message,
    }
}
/// Recovery resubmit gate: same fresh/idle conditions as a new
/// send (valid fresh snapshot, unchanged >=5s). Never bypassed.
fn recovery_ready(valid: bool, fresh: bool, last_changed_at_ms: u64, now: u64) -> bool {
    valid && fresh && now.saturating_sub(last_changed_at_ms) >= 5_000
}
fn unknown_expired(first_unknown_ms: u64, now: u64) -> bool {
    now.saturating_sub(first_unknown_ms) >= UNKNOWN_LIMIT_MS
}
/// Lagged skips stale ticks and continues; only Closed exits.
/// A slow send must never permanently kill its direction (R01).
pub async fn next_tick(rx: &mut tokio::sync::broadcast::Receiver<Tick>) -> bool {
    loop {
        match rx.recv().await {
            Ok(_) => return true,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                eprintln!("heartbeat lagged skipped={n}");
                continue;
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return false,
        }
    }
}
fn pairs(before: &[Turn]) -> Vec<(String, String)> {
    before
        .iter()
        .map(|t| (t.role.clone(), t.text.clone()))
        .collect()
}
fn turns(pairs: Vec<(String, String)>) -> Vec<Turn> {
    pairs
        .into_iter()
        .map(|(role, text)| Turn { role, text })
        .collect()
}
fn encode(state: &State) -> String {
    let v = match state {
        State::Delivered => return "delivered".into(),
        State::Attempting { before, started_ms, session } => serde_json::json!({
            "v":2,"state":"attempting","before":pairs(before),
            "attempt_started_at_ms":started_ms,"session":session}),
        State::Unknown {
            before,
            first_unknown_ms,
            reason,
            session,
        } => serde_json::json!({
            "v":2,"state":"unknown","before":pairs(before),
            "first_unknown_at_ms":first_unknown_ms,"reason":reason,
            "session":session}),
        State::Parked {
            before,
            first_unknown_ms,
            reason,
            ack_confirmed,
            session,
        } => serde_json::json!({
            "v":2,"state":"parked","before":pairs(before),
            "first_unknown_at_ms":first_unknown_ms,"reason":reason,
            "ack_confirmed":ack_confirmed,"session":session}),
        State::Failed { attempts, reason } => serde_json::json!({
            "v":2,"state":"failed","attempts":attempts,"reason":reason}),
        State::Recoverable { before, started_ms, session, message_id, fingerprint, reason } =>
            serde_json::json!({"v":2,"state":"recoverable","before":pairs(before),
            "attempt_started_at_ms":started_ms,"session":session,
            "message_id":message_id,"fingerprint":fingerprint,"reason":reason}),
        State::ClearIntent { stream, created } => serde_json::json!({
            "v":2,"state":"clear_intent","stream":stream,"created":created}),
    };
    v.to_string()
}
fn decode(value: &str, now: u64) -> Option<State> {
    if value == "delivered" {
        return Some(State::Delivered);
    }
    if let Some(rest) = value.strip_prefix("unknown:") {
        // Legacy format: bounded reconciliation from migration time.
        let p: Vec<(String, String)> = serde_json::from_str(rest).ok()?;
        return Some(State::Unknown {
            before: turns(p),
            first_unknown_ms: now,
            reason: "legacy_unknown".into(),
            session: None,
        });
    }
    let v: serde_json::Value = serde_json::from_str(value).ok()?;
    let before = || {
        serde_json::from_value::<Vec<(String, String)>>(v["before"].clone())
            .ok()
            .map(turns)
    };
    let session = || v["session"].as_str()
        .filter(|s| !s.is_empty()).map(str::to_owned);
    match v["state"].as_str()? {
        "attempting" => Some(State::Unknown {
            // Restart with an in-flight intent: reconcile only,
            // original D07 session retained for same-scan check.
            before: before()?,
            first_unknown_ms: v["attempt_started_at_ms"].as_u64().unwrap_or(now),
            reason: "restart_attempting".into(),
            session: session(),
        }),
        "unknown" => Some(State::Unknown {
            before: before()?,
            first_unknown_ms: v["first_unknown_at_ms"].as_u64().unwrap_or(now),
            reason: v["reason"].as_str().unwrap_or_default().into(),
            session: session(),
        }),
        "parked" => Some(State::Parked {
            before: before()?,
            first_unknown_ms: v["first_unknown_at_ms"].as_u64().unwrap_or(now),
            reason: v["reason"].as_str().unwrap_or_default().into(),
            ack_confirmed: v["ack_confirmed"].as_bool().unwrap_or(false),
            session: session(),
        }),
        "recoverable" => {
            let (Some(session), Some(message_id), Some(fingerprint)) = (
                v["session"].as_str().filter(|s| !s.is_empty()),
                v["message_id"].as_str().filter(|s| !s.is_empty()),
                v["fingerprint"].as_str().filter(|s| !s.is_empty()),
            ) else {
                // Proof lost: reconcile only, never resubmit.
                return Some(State::Unknown {
                    before: before()?,
                    first_unknown_ms: now,
                    reason: "recoverable_proof_missing".into(),
                    session: session(),
                });
            };
            Some(State::Recoverable {
                before: before()?,
                started_ms: v["attempt_started_at_ms"].as_u64().unwrap_or(now),
                session: session.into(),
                message_id: message_id.into(),
                fingerprint: fingerprint.into(),
                reason: v["reason"].as_str().unwrap_or_default().into(),
            })
        }
        "failed" => Some(State::Failed {
            attempts: v["attempts"].as_u64().unwrap_or(0) as u32,
            reason: v["reason"].as_str().unwrap_or_default().into(),
        }),
        "clear_intent" => Some(State::ClearIntent {
            stream: v["stream"].as_str()?.into(),
            created: v["created"].as_str()?.into(),
        }),
        _ => None,
    }
}
fn observation_state(state: &State) -> &'static str {
    match state {
        State::Attempting { .. } => "attempting",
        State::Unknown { .. } => "unknown",
        State::Parked { .. } => "parked",
        State::Failed { .. } => "failed",
        State::Recoverable { .. } => "recoverable",
        State::Delivered => "delivered",
        State::ClearIntent { .. } => "clear_intent",
    }
}
fn observe_delivery(id: &str, state: &str, reason: Option<&str>) {
    let nudge = id.starts_with("nudge:");
    let target = if nudge { id.split(':').nth(1) } else { id.split(':').next() };
    if let Some(target) = target {
        if let Some(t) = crate::telemetry::global() {
            let kind = if nudge { format!("nudge_{state}") } else { state.to_string() };
            t.record(&kind, "runtime", Some(target), Some(id), reason);
            t.recent_state(id, state, reason);
        }
    }
}
/// Tool receipts are not peer-Agent speech: delivering one must
/// not make the receiver an awaiting-reply nudge object.
fn is_shell_receipt(body: &str) -> bool {
    body.starts_with("[Bridge Shell Executor] requestId=")
}
pub struct Runtime {
    states: Mutex<HashMap<String, State>>,
    state_file: PathBuf,
    load_failed: bool,
    /// Unfinished blocking sends per target: while present and not
    /// finished, no isolation release and no new send (R02).
    pending_sends: Mutex<HashMap<String, tokio::task::JoinHandle<SendOutcome>>>,
    /// Last delivered normal-communication receiver (1.6.2) and
    /// last nudge send time per target (timer reset, 1.6.5).
    awaiting_reply: Mutex<Option<String>>,
    last_nudge_ms: Mutex<HashMap<String, u64>>,
}
impl Runtime {
    pub fn new() -> Self {
        let state_file = std::env::var("BRIDGE_STATE_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("bridge-delivery-state.txt"));
        Self::load(state_file)
    }
    fn load(state_file: PathBuf) -> Self {
        let mut states = HashMap::new();
        let mut load_failed = false;
        match std::fs::read_to_string(&state_file) {
            Ok(content) => {
                for line in content.lines() {
                    let mut p = line.splitn(2, '\t');
                    match (p.next(), p.next()) {
                        (Some(k), Some(v)) => match decode(v, now_ms()) {
                            Some(s) => {
                                states.insert(k.to_string(), s);
                            }
                            None => load_failed = true,
                        },
                        _ => load_failed = true,
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => load_failed = true,
        }
        if load_failed {
            eprintln!("runtime state load failed: communication degraded, state not overwritten");
        }
        Self {
            states: Mutex::new(states),
            state_file,
            load_failed,
            pending_sends: Mutex::new(HashMap::new()),
            awaiting_reply: Mutex::new(None),
            last_nudge_ms: Mutex::new(HashMap::new()),
        }
    }
    fn persist_map(&self, map: &HashMap<String, State>) -> bool {
        let mut out = String::new();
        for (k, v) in map {
            out.push_str(&format!("{k}\t{}\n", encode(v)));
        }
        let tmp = self.state_file.with_extension("tmp");
        let write = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(out.as_bytes())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &self.state_file)?;
            let dir = match self.state_file.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => std::path::Path::new("."),
            };
            // Rename already landed; dir-sync failure keeps memory
            // uncommitted: no ACK/resend of unconfirmed terminal.
            std::fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        write.is_ok()
    }
    /// Short critical section: candidate from current authority,
    /// atomic replace, then memory commit. Failure keeps old state.
    fn commit(&self, id: &str, state: Option<State>) -> bool {
        let mut states = self.states.lock().unwrap();
        let previous = states.get(id).map(observation_state);
        let next = state.as_ref().map(observation_state);
        let reason = match state.as_ref() {
            Some(State::Unknown { .. }) => Some("delivery_unconfirmed"),
            Some(State::Parked { reason, .. }) if reason.starts_with("failed_exhausted:") => Some("failed_exhausted"),
            Some(State::Parked { .. }) => Some("unknown_isolated"),
            _ => None,
        };
        let mut candidate = states.clone();
        match state {
            Some(s) => {
                candidate.insert(id.to_string(), s);
            }
            None => {
                candidate.remove(id);
            }
        }
        if !self.persist_map(&candidate) {
            eprintln!("runtime persist failed id={id}");
            return false;
        }
        *states = candidate;
        drop(states);
        if previous != next {
            if let Some(kind @ ("delivered" | "unknown" | "parked")) = next {
                observe_delivery(id, kind, reason);
            }
        }
        true
    }
    /// Shared send safety mechanism for normal delivery and nudge:
    /// one in-flight send per target, unfinished handle retained.
    async fn send_bounded(
        &self,
        id: &str,
        target: &str,
        body: &str,
        before: &[Turn],
        gpt: &Arc<GptAdapter>,
        muse: &Arc<MuseAdapter>,
        proof: Option<RecoverProof>,
    ) -> Option<SendOutcome> {
        if self.send_still_running(target) {
            return None;
        }
        let (g, m, body, before) = (gpt.clone(), muse.clone(), body.to_string(), before.to_vec());
        let is_gpt = target == "gpt";
        let id_owned = id.to_string();
        let target_owned = target.to_string();
        let mut handle = tokio::task::spawn_blocking(move || {
            if let Some(t) = crate::telemetry::global() {
                let nudge = id_owned.starts_with("nudge:");
                t.record(if nudge { "nudge_attempt" } else { "attempt" }, "runtime", Some(&target_owned), Some(&id_owned), None);
                t.recent_upsert(&id_owned, &target_owned, if nudge { "nudge" } else { "normal" }, "attempting", &body, None);
            }
            let outcome = if is_gpt {
                g.send_recover(&body, &before, &id_owned, proof.as_ref())
            } else {
                m.send(&body, &before)
            };
            if let SendOutcome::Failed(reason)=&outcome { if reason.contains("prewrite_code=34") { if let Some(t)=crate::telemetry::global() { t.record("draft_blocked", "runtime", Some(&target_owned), Some(&id_owned), Some("draft_blocked")); } }
                if let Some(t) = crate::telemetry::global() {
                    let kind = if id_owned.starts_with("nudge:") { "nudge_failed" } else { "failed" };
                    t.record(kind, "runtime", Some(&target_owned), Some(&id_owned), Some("adapter_failed"));
                    t.recent_state(&id_owned, "failed", Some("adapter_failed"));
                }
            }
            outcome
        });
        match tokio::time::timeout(Duration::from_secs(30), &mut handle).await {
            Ok(Ok(outcome)) => Some(outcome),
            Ok(Err(e)) => Some(SendOutcome::Unknown(format!("send_join:{e}"))),
            Err(_) => match tokio::time::timeout(Duration::from_secs(10), &mut handle).await {
                Ok(Ok(outcome)) => Some(outcome),
                Ok(Err(e)) => Some(SendOutcome::Unknown(format!("send_join:{e}"))),
                Err(_) => {
                    eprintln!("deliver paused target={target} reason=send_not_stopped");
                    self.pending_sends
                        .lock()
                        .expect("pending lock")
                        .insert(target.to_string(), handle);
                    None
                }
            },
        }
    }
    /// Normal delivered (incl. Unknown reconciliation) activates
    /// the receiver as awaiting-reply nudge object (1.6.2/1.6.3).
    fn note_delivered(&self, target: &str) {
        *self.awaiting_reply.lock().expect("awaiting lock") = Some(target.to_string());
    }
    /// A new legal frame from an agent is its reply: clears it as
    /// awaiting object even if the peer queue is still backlogged.
    fn note_legal_reply(&self, source: &str) {
        let mut awaiting = self.awaiting_reply.lock().expect("awaiting lock");
        if awaiting.as_deref() == Some(source) {
            *awaiting = None;
        }
    }
    fn nudge_eligible(&self, target: &str) -> bool {
        self.awaiting_reply
            .lock()
            .expect("awaiting lock")
            .as_deref()
            == Some(target)
    }
    fn send_still_running(&self, target: &str) -> bool {
        let mut pending = self.pending_sends.lock().expect("pending lock");
        match pending.get(target) {
            Some(handle) if !handle.is_finished() => true,
            Some(_) => {
                pending.remove(target);
                false
            }
            None => false,
        }
    }
    fn state_of(&self, id: &str) -> Option<State> {
        self.states.lock().unwrap().get(id).cloned()
    }
    /// Long scheduler (D01/D02): two source Patrol tasks and two
    /// target deliver tasks, all subscribing the unique Heartbeat,
    /// none awaiting another. ticks=0 runs forever (production).
    pub async fn run_ticks(
        self: &Arc<Self>,
        hb: &Arc<Heartbeat>,
        gpt: &Arc<GptAdapter>,
        muse: &Arc<MuseAdapter>,
        ch: &Arc<Channel>,
        ticks: usize,
        heartbeat_ms: u64,
        token: tokio_util::sync::CancellationToken,
        data_dir: PathBuf,
    ) {
        let snapshots: [Arc<Mutex<Snapshot>>; 2] = [
            Arc::new(Mutex::new(Snapshot::default())),
            Arc::new(Mutex::new(Snapshot::default())),
        ];
        let mut handles = vec![];
        // Watch-landed notification: patrol never sends; the muse
        // deliver task wakes, drains normal messages first, then
        // runs the original maybe_nudge. Strict send mutex by
        // single-task execution; patrol is never blocked.
        let watch_notify = Arc::new(tokio::sync::Notify::new());
        for (idx, agent) in [Agent::Gpt, Agent::Muse].into_iter().enumerate() {
            let (rt, hb, gpt, muse, ch, snap, token, watch_notify) = (
                self.clone(),
                hb.clone(),
                gpt.clone(),
                muse.clone(),
                ch.clone(),
                snapshots[idx].clone(),
                token.clone(),
                watch_notify.clone(),
            );
            let data_dir = data_dir.clone();
            handles.push(tokio::spawn(async move {
                let mut patrol = Patrol::new(data_dir);
                let mut pending_read: Option<tokio::task::JoinHandle<Result<Vec<Turn>, String>>> =
                    None;
                let mut pending_watch: Option<
                    tokio::task::JoinHandle<crate::gpt_adapter::AdapterState>,
                > = None;
                let mut rx = hb.subscribe().expect("heartbeat");
                let mut done = 0usize;
                loop {
                    if ticks > 0 && done >= ticks {
                        break;
                    }
                    tokio::select! {
                        _ = token.cancelled() => break,
                        ok = next_tick(&mut rx) => if !ok { break; }
                    }
                    done += 1;
                    let cycle_start = std::time::Instant::now();
                    if agent == Agent::Muse {
                        // Old state unusable from before this cycle's
                        // history read until the new watch sample.
                        snap.lock().unwrap().mark_state_pending();
                    }
                    if pending_read.as_ref().is_some_and(|h| h.is_finished()) {
                        pending_read = None;
                    }
                    let read = if pending_read.is_some() {
                        // Previous read still running: do not start another.
                        Err("read_pending".into())
                    } else {
                        let (g, m) = (gpt.clone(), muse.clone());
                        let mut read_handle = tokio::task::spawn_blocking(move || match agent {
                            Agent::Gpt => g.read_session().map_err(|e| e.to_string()),
                            Agent::Muse => m.history(),
                        });
                        match tokio::time::timeout(Duration::from_secs(5), &mut read_handle).await {
                            Ok(Ok(r)) => r,
                            Ok(Err(e)) => Err(format!("read_join:{e}")),
                            Err(_) => {
                                let _ =
                                    tokio::time::timeout(Duration::from_secs(5), &mut read_handle)
                                        .await;
                                if !read_handle.is_finished() {
                                    pending_read = Some(read_handle);
                                }
                                Err("read_timeout".into())
                            }
                        }
                    };
                    let info = ch.consumer_info(agent.other().subject()).await;
                    if let Some(t) = crate::telemetry::global() {
                        t.channel(agent.other().subject(), info);
                    }
                    if info.is_none() {
                        eprintln!("channel degraded target={}", agent.other().subject());
                    }
                    let read_ok = read.as_ref().is_ok_and(|turns| !turns.is_empty());
                    let source_session = if agent == Agent::Muse { Some(muse.session_id.as_str()) } else { None };
                    let capture = patrol.tick_source(agent, source_session, read, &ch, &snap).await;
                    if agent == Agent::Muse && read_ok {
                        // Finite watch sample after history publish,
                        // sharing this cycle's 5s budget with history:
                        // no cross-cycle overlap, forwarding first.
                        // Until it lands the old state is unusable.
                        let remaining = Duration::from_secs(5)
                            .saturating_sub(cycle_start.elapsed());
                        if pending_watch.as_ref().is_some_and(|h| h.is_finished()) {
                            pending_watch = None;
                        }
                        let state = if remaining < Duration::from_secs(1)
                            || pending_watch.is_some()
                        {
                            // Insufficient budget or previous watch
                            // still running: Unknown, no overlap.
                            crate::gpt_adapter::AdapterState::Unknown
                        } else {
                            let m = muse.clone();
                            let budget = remaining.as_secs();
                            let mut watch_handle =
                                tokio::task::spawn_blocking(move || {
                                    m.watch_state(budget)
                                });
                            match tokio::time::timeout(remaining, &mut watch_handle)
                                .await
                            {
                                Ok(Ok(s)) => s,
                                _ => {
                                    if !watch_handle.is_finished() {
                                        pending_watch = Some(watch_handle);
                                    }
                                    crate::gpt_adapter::AdapterState::Unknown
                                }
                            }
                        };
                        snap.lock().unwrap().observe_state(state, now_ms());
                        // Wake the muse deliver task; it drains
                        // normal messages before maybe_nudge.
                        watch_notify.notify_one();
                    }
                    if let Some(t) = crate::telemetry::global() {
                        let (valid, observed, changed) = {
                            let s = snap.lock().unwrap();
                            (s.valid, s.observed_at_ms, s.last_changed_at_ms)
                        };
                        t.record(if read_ok { "patrol_ok" } else { "patrol_fail" }, "patrol", Some(agent.subject()), None, if read_ok { None } else { Some("read_failed") });
                        t.agent_snapshot(agent.subject(), valid, observed, changed);
                    }
                    if capture.confirmed {
                        rt.note_legal_reply(agent.subject());
                    }
                }
            }));
        }
        for (idx, target) in ["gpt", "muse"].into_iter().enumerate() {
            let (rt, hb, gpt, muse, ch, snap, token, watch_notify) = (
                self.clone(),
                hb.clone(),
                gpt.clone(),
                muse.clone(),
                ch.clone(),
                snapshots[idx].clone(),
                token.clone(),
                watch_notify.clone(),
            );
            handles.push(tokio::spawn(async move {
                let mut rx = hb.subscribe().expect("heartbeat");
                let mut done = 0usize;
                loop {
                    if ticks > 0 && done >= ticks {
                        break;
                    }
                    let mut watch_wake = false;
                    tokio::select! {
                        _ = token.cancelled() => break,
                        ok = next_tick(&mut rx) => if !ok { break; },
                        _ = watch_notify.notified(), if target == "muse" => {
                            watch_wake = true;
                        }
                    }
                    if !watch_wake {
                        done += 1;
                    }
                    // Drain what is ready this tick; each step bounded.
                    // Normal messages always before any nudge.
                    let mut idle = false;
                    for _ in 0..16 {
                        match rt
                            .deliver_one(&ch, target, &gpt, &muse, &snap, heartbeat_ms)
                            .await
                        {
                            DeliverResult::Done => continue,
                            DeliverResult::Idle => {
                                idle = true;
                                break;
                            }
                            _ => break,
                        }
                    }
                    if idle && (target != "muse" || watch_wake) {
                        // Muse nudge only on watch-landed wake,
                        // after normal drain: single entry.
                        rt.maybe_nudge(target, &ch, &gpt, &muse, &snap, heartbeat_ms)
                            .await;
                    }
                }
            }));
        }
        for h in handles {
            let _ = h.await;
        }
    }
    /// Reconcile unconfirmed nudge intents for a target. Returns
    /// true while an intent is still unconfirmed and unexpired:
    /// no normal send and no new nudge on that target. Expired
    /// intents park under their unique key, never overwritten.
    fn nudge_intent_blocking(&self, target: &str, snap: &Snapshot, heartbeat_ms: u64) -> bool {
        let now = now_ms();
        let prefix = format!("nudge:{target}:");
        let intents: Vec<(String, State)> = self
            .states
            .lock()
            .expect("states lock")
            .iter()
            .filter(|(id, s)| {
                id.starts_with(&prefix)
                    && matches!(s, State::Attempting { .. } | State::Unknown { .. })
            })
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect();
        let mut blocking = false;
        for (id, state) in intents {
            let (before, since, session) = match &state {
                State::Attempting { before, started_ms, session } =>
                    (before.clone(), *started_ms, session.clone()),
                State::Unknown { before, first_unknown_ms, session, .. } =>
                    (before.clone(), *first_unknown_ms, session.clone()),
                _ => unreachable!(),
            };
            let confirmed = snap.valid
                && snap.fresh(now, heartbeat_ms)
                && confirm_delivery(&before, &snap.turns, "继续");
            if confirmed {
                if !self.commit(&id, None) {
                    blocking = true;
                } else {
                    observe_delivery(&id, "delivered", None);
                }
            } else if unknown_expired(since, now) && !self.send_still_running(target) {
                if !self.commit(
                    &id,
                    Some(State::Parked {
                        before,
                        first_unknown_ms: since,
                        reason: match &state {
                            State::Unknown { reason, .. } => reason.clone(),
                            _ => "nudge_unknown".into(),
                        },
                        ack_confirmed: true,
                        session,
                    }),
                ) {
                    blocking = true;
                }
            } else {
                blocking = true;
            }
        }
        blocking
    }
    /// 0006 nudge (1.6.2/1.6.3): receiver of last delivered normal
    /// communication, plus GPT independent advancement. Direct send
    /// in the target's own deliver task, shared send mechanism,
    /// normal communication priority, no count cap.
    async fn maybe_nudge(
        &self,
        target: &str,
        ch: &Channel,
        gpt: &Arc<GptAdapter>,
        muse: &Arc<MuseAdapter>,
        snapshot: &Arc<Mutex<Snapshot>>,
        heartbeat_ms: u64,
    ) {
        let enabled = std::env::var("BRIDGE_PM_NUDGE").as_deref() == Ok("1");
        if !enabled {
            return;
        }
        let eligible = self.nudge_eligible(target);
        if !eligible {
            return;
        }
        let pending = match ch.consumer_info(target).await {
            Some((p, a)) => p + a > 0,
            None => true,
        };
        // Fresh snapshot and time after the network query.
        let snap = snapshot.lock().expect("snapshot lock").clone();
        let now = now_ms();
        if self.nudge_intent_blocking(target, &snap, heartbeat_ms) {
            return;
        }
        let unknown = self.send_still_running(target)
            || self
                .states
                .lock()
                .expect("states lock")
                .iter()
                .any(|(id, s)| {
                    id.starts_with(&format!("{target}:"))
                        && matches!(s, State::Unknown { .. } | State::Attempting { .. })
                });
        let last_nudge = self
            .last_nudge_ms
            .lock()
            .expect("nudge lock")
            .get(target)
            .copied()
            .unwrap_or(0);
        if now.saturating_sub(last_nudge) < 30_000
            || !crate::nudge::should_nudge(
                true,
                snap.valid,
                snap.fresh(now, heartbeat_ms),
                now,
                snap.last_changed_at_ms,
                pending,
                unknown,
                target != "muse"
                    || (snap.agent_state == crate::gpt_adapter::AdapterState::Idle
                        && now.saturating_sub(snap.state_observed_at_ms) <= heartbeat_ms),
            )
        {
            return;
        }
        let before = snap.turns.clone();
        let id = format!("nudge:{target}:{now}");
        if !self.commit(
            &id,
            Some(State::Attempting {
                before: before.clone(),
                started_ms: now,
                session: None,
            }),
        ) {
            eprintln!("nudge persist failed target={target}");
            return;
        }
        self.last_nudge_ms
            .lock()
            .expect("nudge lock")
            .insert(target.to_string(), now);
        let Some(outcome) = self.send_bounded(&id, target, "继续", &before, gpt, muse, None).await else {
            return;
        };
        eprintln!("nudge {target} outcome={outcome:?}");
        match outcome {
            SendOutcome::Delivered(_) => {
                if self.commit(&id, None) {
                    observe_delivery(&id, "delivered", None);
                }
            }
            SendOutcome::Unknown(reason) => {
                if !self.commit(
                    &id,
                    Some(State::Unknown {
                        before,
                        first_unknown_ms: now_ms(),
                        reason,
                        session: None,
                    }),
                ) {
                    eprintln!("nudge persist unknown failed target={target}");
                }
            }
            SendOutcome::Failed(_) | SendOutcome::Recoverable(_) => {
                // Nudges are never cross-patrol recovered (D07).
                self.commit(&id, None);
            }
        }
    }
    async fn ack(msg: &async_nats::jetstream::Message, target: &str, id: &str) -> bool {
        let ok = tokio::time::timeout(Duration::from_secs(5), msg.double_ack())
            .await
            .map(|r| r.is_ok())
            .unwrap_or(false);
        if ok {
            crate::telemetry::record("ack", "channel", Some(target), Some(id), None);
        }
        ok
    }
    /// Highest local delivery-state sequence for a target
    /// (Attempting/Unknown/Failed/Delivered/Parked), for the
    /// Issue42 broker-watermark conflict check. Nudge intents use
    /// non-sequence ids and are excluded.
    /// Outer None: state load failed, local state unknown (G2 fail
    /// closed). Inner None: no local sequence for the target.
    pub fn max_local_seq(&self, target: &str) -> Option<Option<u64>> {
        if self.load_failed {
            return None;
        }
        let prefix = format!("{target}:");
        Some(
            self.states
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, s)| !matches!(s, State::ClearIntent { .. }))
                .filter_map(|(id, _)| id.strip_prefix(&prefix))
                .filter_map(|seq| seq.parse::<u64>().ok())
                .max(),
        )
    }
    /// Persist clear-intent before native delete. Refuses to
    /// overwrite any existing delivery state for the same id.
    pub fn record_clear_intent(
        &self,
        target: &str,
        seq: u64,
        stream: &str,
        created: &str,
    ) -> bool {
        if self.load_failed {
            return false;
        }
        let id = format!("{target}:{seq}");
        match self.state_of(&id) {
            Some(State::ClearIntent { stream: s, created: c })
                if s == stream && c == created =>
            {
                true
            }
            Some(_) => false,
            None => self.commit(
                &id,
                Some(State::ClearIntent {
                    stream: stream.into(),
                    created: created.into(),
                }),
            ),
        }
    }
    /// Remove marker only on exact identity match after typed
    /// absent/confirmed delete. Other state is never touched.
    pub fn resolve_clear_intent(
        &self,
        target: &str,
        seq: u64,
        stream: &str,
        created: &str,
    ) -> bool {
        if self.load_failed {
            return false;
        }
        let id = format!("{target}:{seq}");
        match self.state_of(&id) {
            Some(State::ClearIntent { stream: s, created: c })
                if s == stream && c == created =>
            {
                self.commit(&id, None)
            }
            None => true,
            Some(_) => false,
        }
    }
    /// All pending markers; outer None = state unknown.
    pub fn pending_clear_intents(
        &self,
    ) -> Option<Vec<(String, u64, String, String)>> {
        if self.load_failed {
            return None;
        }
        let mut out = Vec::new();
        for (id, state) in self.states.lock().unwrap().iter() {
            if let State::ClearIntent { stream, created } = state {
                let (target, seq) = id.split_once(':')?;
                out.push((
                    target.to_string(),
                    seq.parse().ok()?,
                    stream.clone(),
                    created.clone(),
                ));
            }
        }
        out.sort();
        Some(out)
    }
    pub fn from_state_file(state_file: std::path::PathBuf) -> Self {
        Self::load(state_file)
    }
    pub async fn deliver_one(
        &self,
        ch: &Channel,
        target: &str,
        gpt: &Arc<GptAdapter>,
        muse: &Arc<MuseAdapter>,
        snapshot: &Arc<Mutex<Snapshot>>,
        heartbeat_ms: u64,
    ) -> DeliverResult {
        if self.load_failed {
            return DeliverResult::Error("state_load_failed".into());
        }
        if self.send_still_running(target) {
            return DeliverResult::Waiting;
        }
        {
            let snap = snapshot.lock().expect("snapshot lock").clone();
            if self.nudge_intent_blocking(target, &snap, heartbeat_ms) {
                return DeliverResult::Waiting;
            }
        }
        let consumer = match ch.consumer(target).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!("deliver consumer failed target={target} reason={e}");
                return DeliverResult::Error(e.to_string());
            }
        };
        // F2: hold fetch gate across pull + state decision below.
        let fetch_guard = match ch.try_fetch_guard(target) {
            Ok(g) => g,
            Err(e) if e == FETCH_BUSY => return DeliverResult::Waiting,
            Err(e) => return DeliverResult::Error(e),
        };
        let (body, msg) = match ch.fetch_next_held(target, &consumer, &fetch_guard).await {
            Ok(Some(pair)) => pair,
            Ok(None) => return DeliverResult::Idle,
            // Issue42 clear holds the fetch gate: do not start a new
            // pull; started sends/ACKs/publishes are unaffected.
            Err(e) if e == FETCH_BUSY => return DeliverResult::Waiting,
            Err(e) => {
                eprintln!("deliver fetch failed target={target} reason={e}");
                return DeliverResult::Error(e);
            }
        };
        let Ok(info) = msg.info() else {
            return DeliverResult::Error("msg_info".into());
        };
        let id = format!("{}:{}", target, info.stream_sequence);
        let seq = info.stream_sequence;
        let state = self.state_of(&id);
        // Protected decision captured under the fetch gate; a clear
        // resolving this marker cannot interleave before this point.
        drop(fetch_guard);
        match state {
            Some(State::Delivered) => {
                // Terminal redelivery:补 ACK only, never resend.
                if Self::ack(&msg, target, &id).await {
                    self.commit(&id, None);
                    DeliverResult::Done
                } else {
                    DeliverResult::Waiting
                }
            }
            Some(State::Parked {
                before,
                first_unknown_ms,
                reason,
                session,
                ..
            }) => {
                if Self::ack(&msg, target, &id).await {
                    self.commit(
                        &id,
                        Some(State::Parked {
                            before,
                            first_unknown_ms,
                            reason,
                            ack_confirmed: true,
                            session,
                        }),
                    );
                    DeliverResult::Done
                } else {
                    DeliverResult::Waiting
                }
            }
            Some(State::Unknown {
                before,
                first_unknown_ms,
                reason: _,
                session,
            })
            | Some(State::Attempting {
                before,
                started_ms: first_unknown_ms,
                session,
            }) => {
                let reason = match self.state_of(&id) {
                    Some(State::Unknown { reason, .. }) => reason,
                    _ => "attempting_reconcile".to_string(),
                };
                let now = now_ms();
                // D07 exception reconcile: session-bearing state
                // confirms ONLY via one scan (session+history
                // together) matching the original session; patrol
                // turns alone never ACK it. Sessionless legacy/
                // normal state keeps the patrol confirm.
                let confirmed = if let (Some(session), "gpt") = (&session, target) {
                    let g = gpt.clone();
                    tokio::task::spawn_blocking(move || g.read_snapshot())
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .is_some_and(|sc| reconcile_confirm(session, &sc, &before, &body))
                } else if session.is_some() {
                    false
                } else {
                    let snap = snapshot.lock().unwrap();
                    snap.fresh(now, heartbeat_ms) && confirm_delivery(&before, &snap.turns, &body)
                };
                if confirmed {
                    if !self.commit(&id, Some(State::Delivered)) {
                        return DeliverResult::Error("persist_delivered".into());
                    }
                    eprintln!("deliver {target} seq={seq} outcome Delivered reconciled");
                    if !is_shell_receipt(&body) {
                        self.note_delivered(target);
                    }
                    if Self::ack(&msg, target, &id).await {
                        self.commit(&id, None);
                        DeliverResult::Done
                    } else {
                        DeliverResult::Waiting
                    }
                } else if unknown_expired(first_unknown_ms, now) {
                    // Isolate: persist Parked first, then release head.
                    let parked = State::Parked {
                        before,
                        first_unknown_ms,
                        reason: reason.clone(),
                        ack_confirmed: false,
                        session: session.clone(),
                    };
                    if !self.commit(&id, Some(parked)) {
                        return DeliverResult::Error("persist_parked".into());
                    }
                    eprintln!("deliver {target} seq={seq} outcome Parked reason={reason}");
                    if Self::ack(&msg, target, &id).await {
                        if let Some(State::Parked {
                            before,
                            first_unknown_ms,
                            reason,
                            session,
                            ..
                        }) = self.state_of(&id)
                        {
                            self.commit(
                                &id,
                                Some(State::Parked {
                                    before,
                                    first_unknown_ms,
                                    reason,
                                    ack_confirmed: true,
                                    session,
                                }),
                            );
                        }
                        DeliverResult::Done
                    } else {
                        DeliverResult::Waiting
                    }
                } else {
                    DeliverResult::Waiting
                }
            }
            Some(State::ClearIntent { stream, created }) => {
                // G1: never Adapter-send or mark Delivered. One
                // bounded readback per heartbeat fetch; absent with
                // matching stream identity resolves the marker and
                // releases the head, present/unknown keeps waiting.
                // The other direction, patrol and publish continue.
                if ch.message_absent(seq, &stream, &created).await {
                    if !self.resolve_clear_intent(target, seq, &stream, &created) {
                        return DeliverResult::Error("persist_clear_intent_resolve".into());
                    }
                    eprintln!("deliver {target} seq={seq} clear-intent absent, marker resolved");
                    // F3: absent needs no ordinary ACK and must not
                    // count as ACK/Delivered; dropping the held
                    // message safely releases the head.
                    drop(msg);
                    DeliverResult::Done
                } else {
                    eprintln!("deliver {target} seq={seq} clear-intent pending, send blocked");
                    DeliverResult::Waiting
                }
            }
            existing => {
                // New send or explicit-failure retry.
                let attempts = match &existing {
                    Some(State::Failed { attempts, .. }) => *attempts,
                    _ => 0,
                };
                let recover_proof = match &existing {
                    Some(State::Recoverable { session, message_id, fingerprint, reason, .. }) =>
                        Some(RecoverProof { session: session.clone(),
                            message_id: message_id.clone(),
                            fingerprint: fingerprint.clone(), reason: reason.clone() }),
                    _ => None,
                };
                let before = if let (Some(proof), Some(State::Recoverable { before, .. })) =
                    (&recover_proof, &existing) {
                    if proof.message_id != id
                        || proof.fingerprint != body_fingerprint(&body) {
                        // Proof does not bind this message: reconcile only.
                        if !self.commit(&id, Some(State::Unknown {
                            before: before.clone(), first_unknown_ms: now_ms(),
                            reason: "recoverable_proof_mismatch".into(),
                            session: Some(proof.session.clone()),
                        })) { return DeliverResult::Error("persist_unknown".into()); }
                        return DeliverResult::Waiting;
                    }
                    // Cross-patrol: fresh_echo reconcile first, zero resend.
                    let snap = snapshot.lock().unwrap().clone();
                    let now = now_ms();
                    // ONE AX scan: session+history from same snapshot.
                    // Never patrol turns + separate identity read: a
                    // session switch between reads could false-ACK.
                    let scan = if target == "gpt" {
                        let g = gpt.clone();
                        tokio::task::spawn_blocking(move || g.read_snapshot())
                            .await.ok().and_then(|r| r.ok())
                    } else { None };
                    if scan.as_ref().is_some_and(|sc|
                        reconcile_confirm(&proof.session, sc, before, &body)) {
                        drop(snap);
                        if !self.commit(&id, Some(State::Delivered)) {
                            return DeliverResult::Error("persist_delivered".into());
                        }
                        if !is_shell_receipt(&body) { self.note_delivered(target); }
                        if Self::ack(&msg, target, &id).await {
                            self.commit(&id, None);
                            return DeliverResult::Done;
                        }
                        return DeliverResult::Waiting;
                    }
                    // Resubmit only through the fresh/idle gate.
                    if !recovery_ready(snap.valid, snap.fresh(now, heartbeat_ms),
                                       snap.last_changed_at_ms, now) {
                        return DeliverResult::Waiting;
                    }
                    before.clone()
                } else {
                    let snap = snapshot.lock().unwrap();
                    let now = now_ms();
                    if !snap.fresh(now, heartbeat_ms)
                        || now.saturating_sub(snap.last_changed_at_ms) < 5_000
                    {
                        return DeliverResult::Waiting;
                    }
                    snap.turns.clone()
                };
                let started_ms = now_ms();
                let attempt_session = recover_proof.as_ref().map(|p| p.session.clone());
                // Persist Attempting (retaining original before+session)
                // BEFORE any recovery press: crash during press
                // leaves Attempting -> reconcile only, never blind
                // resend from stale Recoverable proof. Trusted
                // 35+own-write outcome re-commits Recoverable;
                // Wait restores existing proof.
                if !self.commit(
                    &id,
                    Some(State::Attempting {
                        before: before.clone(),
                        started_ms,
                        session: attempt_session.clone(),
                    }),
                ) {
                    // Intent not persisted: zero send.
                    return DeliverResult::Error("persist_attempting".into());
                }
                let Some(outcome) = self.send_bounded(&id, target, &body, &before, gpt, muse, recover_proof).await
                else {
                    return DeliverResult::Waiting;
                };
                match outcome {
                    SendOutcome::Delivered(reason) => {
                        eprintln!("deliver {target} seq={seq} outcome Delivered {reason}");
                        if !is_shell_receipt(&body) {
                            self.note_delivered(target);
                        }
                        if !self.commit(&id, Some(State::Delivered)) {
                            return DeliverResult::Error("persist_delivered".into());
                        }
                        if Self::ack(&msg, target, &id).await {
                            self.commit(&id, None);
                            DeliverResult::Done
                        } else {
                            DeliverResult::Waiting
                        }
                    }
                    SendOutcome::Unknown(reason) => {
                        eprintln!("deliver {target} seq={seq} outcome Unknown {reason}");
                        if !self.commit(
                            &id,
                            Some(State::Unknown {
                                before,
                                first_unknown_ms: now_ms(),
                                reason,
                                session: attempt_session,
                            }),
                        ) {
                            // Attempting remains; reconcile, never resend.
                            return DeliverResult::Error("persist_unknown".into());
                        }
                        DeliverResult::Waiting
                    }
                    SendOutcome::Recoverable(proof) => {
                        eprintln!("deliver {target} seq={seq} outcome Recoverable {}", proof.reason);
                        if proof.message_id != id
                            || proof.fingerprint != body_fingerprint(&body)
                            || proof.session.is_empty() {
                            if !self.commit(&id, Some(State::Unknown {
                                before, first_unknown_ms: now_ms(),
                                reason: "recoverable_proof_mismatch".into(),
                                session: Some(proof.session.clone()),
                            })) { return DeliverResult::Error("persist_unknown".into()); }
                            return DeliverResult::Waiting;
                        }
                        if !self.commit(&id, Some(State::Recoverable {
                            before, started_ms, session: proof.session,
                            message_id: proof.message_id,
                            fingerprint: proof.fingerprint, reason: proof.reason,
                        })) { return DeliverResult::Error("persist_recoverable".into()); }
                        DeliverResult::Waiting
                    }
                    SendOutcome::Failed(reason) => {
                        eprintln!("deliver {target} seq={seq} outcome Failed {reason}");
                        match classify_failed(&reason) {
                            FailedKind::Wait => {
                                // Explicit pre-write refusal: revoke intent.
                                if !self.commit(&id, existing) {
                                    return DeliverResult::Error("persist_revoke".into());
                                }
                                DeliverResult::Waiting
                            }
                            FailedKind::Unavailable => {
                                eprintln!(
                                    "deliver target unavailable target={target} reason={reason}"
                                );
                                if !self.commit(&id, existing) {
                                    return DeliverResult::Error("persist_revoke".into());
                                }
                                DeliverResult::Waiting
                            }
                            FailedKind::Message => {
                                let attempts = attempts + 1;
                                if attempts >= FAILED_LIMIT {
                                    let parked = State::Parked {
                                        before,
                                        first_unknown_ms: started_ms,
                                        reason: format!("failed_exhausted:{reason}"),
                                        ack_confirmed: false,
                                        session: attempt_session.clone(),
                                    };
                                    if !self.commit(&id, Some(parked)) {
                                        return DeliverResult::Error("persist_parked".into());
                                    }
                                    if Self::ack(&msg, target, &id).await {
                                        if let Some(State::Parked {
                                            before,
                                            first_unknown_ms,
                                            reason,
                                            session,
                                            ..
                                        }) = self.state_of(&id)
                                        {
                                            self.commit(
                                                &id,
                                                Some(State::Parked {
                                                    before,
                                                    first_unknown_ms,
                                                    reason,
                                                    ack_confirmed: true,
                                                    session,
                                                }),
                                            );
                                        }
                                        DeliverResult::Done
                                    } else {
                                        DeliverResult::Waiting
                                    }
                                } else if !self
                                    .commit(&id, Some(State::Failed { attempts, reason }))
                                {
                                    return DeliverResult::Error("persist_failed".into());
                                } else {
                                    DeliverResult::Waiting
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tmp_state(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bridge2-{name}-{}.txt", std::process::id()))
    }
    #[test]
    fn unknown_isolation_bounds() {
        // Group 2: 30s bound, first-unknown never refreshed.
        assert!(!unknown_expired(1_000, 30_999));
        assert!(unknown_expired(1_000, 31_000));
        let s = State::Unknown {
            before: vec![],
            first_unknown_ms: 1_000,
            reason: "r".into(),
            session: Some("s".into()),
        };
        let back = decode(&encode(&s), 99_000).unwrap();
        assert_eq!(back, s);
    }
    #[test]
    fn persist_and_ack_faults() {
        // Group 3: concurrent targets do not overwrite; restart
        // Attempting becomes Unknown; legacy unknown migrates.
        let file = tmp_state("persist");
        let _ = std::fs::remove_file(&file);
        let rt = Arc::new(Runtime::load(file.clone()));
        let a = rt.clone();
        let b = rt.clone();
        let t1 = std::thread::spawn(move || {
            a.commit(
                "gpt:1",
                Some(State::Attempting {
                    before: vec![],
                    started_ms: 10,
                    session: None,
                }),
            )
        });
        let t2 = std::thread::spawn(move || b.commit("muse:1", Some(State::Delivered)));
        assert!(t1.join().unwrap() && t2.join().unwrap());
        let rt2 = Runtime::load(file.clone());
        assert!(matches!(
            rt2.state_of("gpt:1"),
            Some(State::Unknown {
                first_unknown_ms: 10,
                ..
            })
        ));
        assert_eq!(rt2.state_of("muse:1"), Some(State::Delivered));
        let legacy = decode("unknown:[[\"user\",\"hi\"]]", 5_000).unwrap();
        assert!(matches!(
            legacy,
            State::Unknown {
                first_unknown_ms: 5_000,
                ..
            }
        ));
        let parked = State::Parked {
            before: vec![],
            first_unknown_ms: 1,
            reason: "x".into(),
            ack_confirmed: true,
            session: Some("s".into()),
        };
        assert_eq!(decode(&encode(&parked), 9).unwrap(), parked);
        let _ = std::fs::remove_file(&file);
    }
    #[test]
    fn boundary_classification() {
        // Group 4: wait/unavailable/message failure are distinct.
        assert_eq!(classify_failed("prewrite_code=12"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=34"), FailedKind::Wait);
        // Bare/unproven 35 never Wait; verified submit_not_taken does.
        assert_ne!(classify_failed("prewrite_code=35"), FailedKind::Wait);
        assert_eq!(classify_failed("submit_not_taken"), FailedKind::Wait);
        // Recovery gate = fresh/idle, no bypass.
        assert!(recovery_ready(true, true, 0, 5_000));
        assert!(!recovery_ready(false, true, 0, 5_000));
        assert!(!recovery_ready(true, false, 0, 5_000));
        assert!(!recovery_ready(true, true, 4_000, 5_000));
        // Persisted proof round-trips; missing proof -> Unknown.
        let st = State::Recoverable {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: "s".into(), message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), reason: "prepress_timeout".into(),
        };
        assert_eq!(decode(&encode(&st), 9), Some(st));
        let broken = encode(&State::Recoverable {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: String::new(), message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), reason: "prepress_timeout".into(),
        });
        assert!(matches!(decode(&broken, 9), Some(State::Unknown { .. })));
        // Recovery submit crash: Attempting (original before) was
        // persisted before press; restart decodes to Unknown
        // reconcile-only, never Recoverable blind resend.
        let crash = encode(&State::Attempting {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: Some("s".into()),
        });
        // Original session survives Recoverable->Attempting->Unknown
        // so exception reconcile can same-scan verify it.
        assert_eq!(decode(&crash, 9), Some(State::Unknown {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            first_unknown_ms: 7, reason: "restart_attempting".into(),
            session: Some("s".into()),
        }));
        let unk = State::Unknown {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            first_unknown_ms: 7, reason: "echo_missing".into(),
            session: Some("s".into()),
        };
        assert_eq!(decode(&encode(&unk), 9), Some(unk));
        assert_eq!(classify_failed("prewrite_code=32"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=17"), FailedKind::Unavailable);
        assert_eq!(classify_failed("prewrite_code=30"), FailedKind::Unavailable);
        assert_eq!(classify_failed("prewrite_code=33"), FailedKind::Unavailable);
        assert_eq!(classify_failed("prewrite_code=31"), FailedKind::Message);
        assert_eq!(classify_failed("identity"), FailedKind::Unavailable);
    }
    #[tokio::test]
    async fn watch_notify_permit_wakes_deliver() {
        let n = Arc::new(tokio::sync::Notify::new());
        n.notify_one();
        tokio::time::timeout(Duration::from_secs(1), n.notified())
            .await
            .expect("permit wake");
    }
    #[tokio::test]
    async fn lagged_subscriber_continues() {
        // Group 1: slow subscriber skips stale ticks, never exits.
        let (tx, mut rx) = tokio::sync::broadcast::channel::<Tick>(1);
        for seq in 1..=3 {
            let _ = tx.send(Tick {
                sequence: seq,
                emitted_at: tokio::time::Instant::now(),
            });
        }
        assert!(next_tick(&mut rx).await);
        drop(tx);
        assert!(!next_tick(&mut rx).await);
    }
    #[test]
    fn persist_failure_keeps_state() {
        // Group 3: write failure -> no state advance, no send/ACK.
        let file = std::env::temp_dir()
            .join("bridge2-no-such-dir-xyz")
            .join("state.txt");
        let rt = Runtime::load(file);
        assert!(!rt.commit("gpt:1", Some(State::Delivered)));
        assert_eq!(rt.state_of("gpt:1"), None);
    }
    #[tokio::test]
    async fn unfinished_send_blocks_target() {
        // Group 2: old send not exited -> no release, no new send.
        let rt = Runtime::load(tmp_state("pending"));
        let handle = tokio::task::spawn_blocking(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            SendOutcome::Unknown("late".into())
        });
        rt.pending_sends
            .lock()
            .unwrap()
            .insert("gpt".into(), handle);
        assert!(rt.send_still_running("gpt"));
        assert!(!rt.send_still_running("muse"));
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        assert!(!rt.send_still_running("gpt"));
    }
    #[test]
    fn relative_state_file_writes_and_reloads() {
        // Group 3: default relative path (empty parent) persists.
        let name = format!("bridge2-relative-{}.txt", std::process::id());
        let rt = Runtime::load(PathBuf::from(&name));
        assert!(rt.commit("gpt:1", Some(State::Delivered)));
        let back = Runtime::load(PathBuf::from(&name));
        assert_eq!(back.state_of("gpt:1"), Some(State::Delivered));
        let _ = std::fs::remove_file(&name);
    }
    #[test]
    fn nudge_intent_reconcile_and_isolation() {
        // Unexpired intent blocks; expired parks uniquely; other
        // target unaffected; confirmed intent clears.
        let rt = Runtime::load(tmp_state("nudge-intent"));
        let now = now_ms();
        assert!(rt.commit(
            &format!("nudge:gpt:{now}"),
            Some(State::Unknown {
                before: vec![],
                first_unknown_ms: now,
                reason: "x".into(),
                session: None,
            }),
        ));
        let snap = Snapshot {
            turns: vec![],
            observed_at_ms: now,
            last_changed_at_ms: now,
            valid: true,
        ..Default::default() };
        assert!(rt.nudge_intent_blocking("gpt", &snap, 5_000));
        assert!(!rt.nudge_intent_blocking("muse", &snap, 5_000));
        let old = now - 31_000;
        assert!(rt.commit(
            &format!("nudge:muse:{old}"),
            Some(State::Attempting {
                before: vec![],
                started_ms: old,
                session: None,
            }),
        ));
        assert!(!rt.nudge_intent_blocking("muse", &snap, 5_000));
        assert!(matches!(
            rt.state_of(&format!("nudge:muse:{old}")),
            Some(State::Parked { .. })
        ));
    }
    #[test]
    fn nudge_object_transitions() {
        let rt = Runtime::load(tmp_state("nudge-object"));
        // Cold start: nobody eligible.
        assert!(!rt.nudge_eligible("gpt"));
        assert!(!rt.nudge_eligible("muse"));
        // Muse message delivered to GPT: GPT awaiting (1.6.3).
        rt.note_delivered("gpt");
        assert!(rt.nudge_eligible("gpt"));
        // GPT legal reply clears even before Muse delivery.
        rt.note_legal_reply("gpt");
        assert!(!rt.nudge_eligible("gpt"));
        // GPT message delivered to Muse; Muse legal reply clears
        // while GPT queue may still be backlogged.
        rt.note_delivered("muse");
        assert!(rt.nudge_eligible("muse"));
        rt.note_legal_reply("muse");
        assert!(!rt.nudge_eligible("muse"));
    }
    #[test]
    fn historical_same_body_protection() {
        // Group 5: old same body is not proof; new before can prove.
        let old = vec![Turn {
            role: "user".into(),
            text: "same".into(),
        }];
        assert!(!confirm_delivery(&old, &old, "same"));
        let mut after = old.clone();
        after.push(Turn {
            role: "user".into(),
            text: "same".into(),
        });
        assert!(confirm_delivery(&old, &after, "same"));
    }
}
