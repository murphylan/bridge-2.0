const SEND_WAIT_SECS: u64 = 30;
const SEND_REAP_SECS: u64 = 10;
use crate::channel::{Channel, FETCH_BUSY};
use crate::gpt_adapter::{body_fingerprint, confirm_delivery, merge_latest_stage, read_proof_file, reconcile_confirm, reconcile_confirm_proof, verify_reconcile_credential, ClearOutcome, GptAdapter, RecoverProof, SendOutcome, Turn};
use crate::heartbeat::{Heartbeat, Tick};
use crate::muse_adapter::{MuseAdapter, WATCH_TIMEOUT_SECS};
use crate::patrol::{now_ms, Agent, Patrol, Snapshot};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
/// D01-D05 delivery state (F02-PATROL method spec, 46ac22d).
/// One authoritative state table/file; short critical section
/// serializes candidate construction + atomic replace + memory
/// commit. The lock is never held across NATS or Agent calls.
pub const UNKNOWN_LIMIT_MS: u64 = 30_000;
/// 0117 PR74: age after which a pending patrol worker is
/// reported stuck (3 cycles). Reporting only: a started
/// blocking worker cannot be aborted, so its pending slot is
/// released ONLY after the worker really finishes and its
/// JoinHandle is reaped. Same target+operation never overlaps;
/// the stuck direction degrades to read_unknown/Unknown while
/// heartbeat and the other direction keep running (separate
/// patrol tasks). Adapter subprocesses are already bounded
/// (kill+reap process group), so a healthy worker finishes
/// well before this threshold.
pub const PENDING_READ_LIMIT_MS: u64 = 15_000;
fn pending_worker_stuck(age_ms: u64) -> bool {
    age_ms >= PENDING_READ_LIMIT_MS
}
/// One in-flight blocking patrol worker (Reader or Watch).
struct PendingWorker<T> {
    handle: tokio::task::JoinHandle<T>,
    started: std::time::Instant,
    stuck_logged: bool,
}
impl<T> PendingWorker<T> {
    fn new(handle: tokio::task::JoinHandle<T>) -> Self {
        Self { handle, started: std::time::Instant::now(),
               stuck_logged: false }
    }
}
/// Reap a finished pending worker (awaiting its JoinHandle
/// confirms real termination; result discarded). Returns true
/// when the slot is free for a new worker. An unfinished
/// worker is NEVER aborted/dropped to free the slot.
async fn reap_pending_worker<T>(
    pending: &mut Option<PendingWorker<T>>,
    label: &str,
) -> bool {
    let Some(w) = pending.as_mut() else { return true };
    if w.handle.is_finished() {
        let w = pending.take().expect("pending present");
        let age_ms = w.started.elapsed().as_millis();
        let _ = w.handle.await;
        eprintln!("patrol {label} worker reaped age_ms={age_ms}");
        return true;
    }
    let age_ms = w.started.elapsed().as_millis() as u64;
    if pending_worker_stuck(age_ms) && !w.stuck_logged {
        w.stuck_logged = true;
        eprintln!(
            "patrol {label} worker stuck age_ms={age_ms} \
             pending retained, no overlap");
    }
    false
}
pub const FAILED_LIMIT: u32 = 3;
/// 0115: bounded cross-patrol recovery attempts; then Parked
/// retaining proof (ack/release head), never an infinite loop.
pub const RECOVERY_LIMIT: u32 = 3;
/// 0115 gate exception: minimized GPT makes patrol reads fail,
/// snapshot invalid/fresh=false forever, and force-restore lives
/// inside Sender downstream of the fresh gate (circular deadlock).
/// After the snapshot has been invalid this long, allow ONE
/// rate-limited Sender entry with retained last-valid turns;
/// Sender force-restores and its own busy/session/draft checks
/// decide. Never for recovery/proof states, never Muse.
pub const GATE_EXCEPTION_INVALID_MS: u64 = 15_000;
pub const GATE_EXCEPTION_BACKOFF_MS: u64 = 30_000;
/// 3.12B: head blocked at least this long (cross-patrol) before
/// a recovery batch may form; normal queueing never merges.
pub const BATCH_BLOCKED_MS: u64 = 10_000;
pub const BATCH_MAX_BYTES: usize = 32_000;
fn gate_exception_due(target:&str, fresh:bool, turns:usize,
    observed_at_ms:u64, last_attempt_ms:u64, now:u64) -> bool {
    target=="gpt" && !fresh && turns>0 && observed_at_ms>0
        && now.saturating_sub(observed_at_ms)>=GATE_EXCEPTION_INVALID_MS
        && now.saturating_sub(last_attempt_ms)>=GATE_EXCEPTION_BACKOFF_MS
}
/// 3.12B merged body: explicit boundaries, originals verbatim,
/// stream order, duplicates retained. Pure for tests.
fn merge_batch_body(target:&str, members:&[(u64,String)]) -> String {
    let mut out=format!("[Bridge backlog batch {target}:{}-{} count={}]\n",
        members.first().map(|m|m.0).unwrap_or(0),
        members.last().map(|m|m.0).unwrap_or(0), members.len());
    for (seq,body) in members {
        out.push_str(&format!("--- seq={seq} ---\n{body}\n"));
    }
    out
}
fn batch_id(target:&str)->String{format!("batch:{target}")}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Attempting {
        before: Vec<Turn>,
        started_ms: u64,
        /// D07: original session retained Recoverable->Attempting
        /// ->Unknown(->Parked); None only for non-D07 sends.
        session: Option<String>,
        /// 0115: proof+attempts retained ONLY for recovery
        /// attempts. Normal sends persist no proof here: ownership
        /// proof is the sender proof file, written after AXValue
        /// write + readback, never pre-written by Runtime.
        message_id: Option<String>,
        fingerprint: Option<String>,
        stage: Option<String>,
        attempts: u32,
    },
    Unknown {
        before: Vec<Turn>,
        first_unknown_ms: u64,
        reason: String,
        session: Option<String>,
        /// 0115: prior ownership proof retained through Unknown.
        message_id: Option<String>,
        fingerprint: Option<String>,
        stage: Option<String>,
        attempts: u32,
    },
    Parked {
        before: Vec<Turn>,
        first_unknown_ms: u64,
        reason: String,
        ack_confirmed: bool,
        session: Option<String>,
        /// 0115: proof retained in Parked; proof-less historical
        /// Parked (None/None) is unchanged and never replayed.
        message_id: Option<String>,
        fingerprint: Option<String>,
        stage: Option<String>,
        attempts: u32,
    },
    Failed {
        attempts: u32,
        reason: String,
        draft_probes: u32,
    },
    /// D07: persisted own-write proof; retain intent/FIFO head.
    Recoverable {
        before: Vec<Turn>,
        started_ms: u64,
        session: String,
        message_id: String,
        fingerprint: String,
        stage: String,
        reason: String,
        /// 0115: recovery attempts already consumed (max 3).
        attempts: u32,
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
    /// 3.12B recovery batch, stored under id `batch:<target>`.
    /// stage: sending|unknown|acking|failed_wait|parking.
    /// Members are (seq,fingerprint) in stream order; cursor =
    /// next member to ACK. Persisted before the single merged
    /// submit; Delivered (acking) persisted before any member
    /// ACK. Failed is proven-not-submitted: Wait/Unavailable
    /// dissolve to the ordinary path, Message transfers
    /// attempts/reason to the head State::Failed. Unknown:
    /// fresh exact echo only; past UNKNOWN_LIMIT_MS members
    /// Park in order (never Delivered, never resent).
    Batch {
        created: String,
        cutoff: u64,
        members: Vec<(u64,String)>,
        merged_fingerprint: String,
        before: Vec<Turn>,
        stage: String,
        cursor: usize,
        started_ms: u64,
        reason: String,
        attempts: u32,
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
            "12" | "32" => FailedKind::Wait,
            // 0115A §3.12A5: code34 (incl. structured
            // 34:<reason>) is bounded Message failure: attempts
            // persist and Park at FAILED_LIMIT. No unconditional
            // revoke-and-resend loop invoking the sender forever.
            // Persistent editor block (foreign/unknown draft):
            // Wait at head, read-only prewrite probe each patrol,
            // never consume/isolate subsequent queue. Other 34
            // reasons are bounded Message failures.
            s if s == "34" || s.starts_with("34:foreign_draft") || s == "34:unknown" =>
                FailedKind::Wait,
            _ if code.starts_with("34:") => FailedKind::Message,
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
/// A proven zero-press write can proceed to Sender's exact draft checks
/// on a fresh snapshot. Assistant rendering alone must not starve it.
fn recovery_ready(stage: &str, snap: &Snapshot, now: u64, heartbeat_ms: u64) -> bool {
    // valid+fresh only: no extra stable wait (deleted ruling);
    // uncertain submissions remain reconcile-only.
    snap.fresh(now, heartbeat_ms)
        && matches!(stage, "write_pending" | "readback" | "maybe_submitted")
}
// No scan or stale evidence must not keep the head alive past its deadline.
// A verified draft at the retry limit can still enter safe disposal.
fn recovery_evidence_expired(start: u64, now: u64, attempts: u32,
                             continuous: bool, ready: bool) -> bool {
    unknown_expired(start, now) && (!continuous || (!recovery_exhausted(attempts) && !ready))
}
fn recovery_exhausted(attempts: u32) -> bool {
    attempts >= RECOVERY_LIMIT
}
fn echo_count(rows: &[Turn], body: &str) -> usize {
    rows.iter()
        .filter(|r| r.role == "user" && r.text.contains(body.trim()))
        .count()
}
/// Check the proof-bound session and the original user-history anchor.
fn recovery_scan_ok(scan: Option<&(Option<String>, Vec<Turn>)>,
                    session: &str, before: &[Turn], body: &str) -> bool {
    let Some((scan_session, rows)) = scan else { return false; };
    if scan_session.as_deref() != Some(session) { return false; }
    if echo_count(rows, body) > echo_count(before, body) { return false; }
    crate::gpt_adapter::history_continuous(before, rows)
}
/// 0115: proof file derived from the state file + sanitized id.
fn preserved_draft_probes(existing: &Option<State>) -> u32 {
    match existing {
        Some(State::Failed { reason, draft_probes, .. }) if reason == "foreign_draft_wait" => *draft_probes,
        _ => 0,
    }
}
fn prior_unclosed_proof(state_file: &Path, target: &str, seq: u64) -> Option<String> {
    let dir = state_file.parent()?;
    let prefix = format!("{}.proof-{target}-", state_file.file_name()?.to_string_lossy());
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).find_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let s: u64 = name.strip_prefix(&prefix)?.strip_suffix(".json")?.parse().ok()?;
        if s >= seq { return None; }
        let id = format!("{target}:{s}");
        read_proof_file(&e.path(), &id, None).map(|_| id)
    })
}
fn match_own_draft(state_file: &Path, target: &str, seq: u64, fp: &str) -> Option<RecoverProof> {
    let dir = state_file.parent()?;
    let prefix = format!("{}.proof-{target}-", state_file.file_name()?.to_string_lossy());
    let mut found: Vec<RecoverProof> = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(s) = name.strip_prefix(&prefix).and_then(|n| n.strip_suffix(".json")).and_then(|n| n.parse::<u64>().ok()) else { continue };
        if s >= seq { continue; }
        let id = format!("{target}:{s}");
        if let Some(p) = read_proof_file(&e.path(), &id, Some(fp)) { found.push(p); }
    }
    if found.len() == 1 { found.pop() } else { None }
}
fn proof_file_path(state_file: &Path, id: &str) -> PathBuf {
    let sanitized: String = id.chars().map(|c|
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c }
        else { '-' }).collect();
    PathBuf::from(format!("{}.proof-{}.json",
                           state_file.display(), sanitized))
}
/// Murphy ruling: own residual draft may be recovery-pressed once
/// even at maybe_submitted; persisted marker prevents repeats.
fn claim_recovery_press(state_file: &Path, id: &str) -> bool {
    let marker = proof_file_path(state_file, id).with_extension("recovery-press");
    use std::io::Write;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&marker) {
        Ok(mut f) => f.write_all(b"1").is_ok() && f.sync_all().is_ok(),
        Err(_) => false,
    }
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
        State::Attempting { before, started_ms, session,
                            message_id, fingerprint, stage, attempts } =>
            serde_json::json!({
            "v":2,"state":"attempting","before":pairs(before),
            "attempt_started_at_ms":started_ms,"session":session,
            "message_id":message_id,"fingerprint":fingerprint,"stage":stage,
            "attempts":attempts}),
        State::Unknown {
            before,
            first_unknown_ms,
            reason,
            session,
            message_id,
            fingerprint,
            stage,
            attempts,
        } => serde_json::json!({
            "v":2,"state":"unknown","before":pairs(before),
            "first_unknown_at_ms":first_unknown_ms,"reason":reason,
            "session":session,"message_id":message_id,
            "fingerprint":fingerprint,"stage":stage,"attempts":attempts}),
        State::Parked {
            before,
            first_unknown_ms,
            reason,
            ack_confirmed,
            session,
            message_id,
            fingerprint,
            stage,
            attempts,
        } => serde_json::json!({
            "v":2,"state":"parked","before":pairs(before),
            "first_unknown_at_ms":first_unknown_ms,"reason":reason,
            "ack_confirmed":ack_confirmed,"session":session,
            "message_id":message_id,"fingerprint":fingerprint,"stage":stage,
            "attempts":attempts}),
        State::Failed { attempts, reason, draft_probes } => serde_json::json!({
            "v":2,"state":"failed","attempts":attempts,"reason":reason,"draft_probes":draft_probes}),
        State::Recoverable { before, started_ms, session, message_id, fingerprint, stage, reason, attempts } =>
            serde_json::json!({"v":2,"state":"recoverable","before":pairs(before),
            "attempt_started_at_ms":started_ms,"session":session,
            "message_id":message_id,"fingerprint":fingerprint,"stage":stage,
            "reason":reason,"attempts":attempts}),
        State::ClearIntent { stream, created } => serde_json::json!({
            "v":2,"state":"clear_intent","stream":stream,"created":created}),
        State::Batch { created, cutoff, members, merged_fingerprint,
                       before, stage, cursor, started_ms, reason, attempts } =>
            serde_json::json!({"v":2,"state":"batch","created":created,
            "cutoff":cutoff,"members":members,
            "merged_fingerprint":merged_fingerprint,
            "before":pairs(before),"stage":stage,"cursor":cursor,
            "started_ms":started_ms,"reason":reason,"attempts":attempts}),
    };
    v.to_string()
}
pub fn protected_seqs(state_file: &Path) -> Result<std::collections::HashSet<u64>, String> {
    let mut out = std::collections::HashSet::new();
    let content = match std::fs::read_to_string(state_file) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.to_string()),
    };
    for line in content.lines() {
        let mut p = line.splitn(2, '\t');
        let (k, v) = match (p.next(), p.next()) { (Some(k), Some(v)) => (k, v), _ => return Err("state parse failed".into()) };
        let s = decode(v, now_ms()).ok_or("state decode failed")?;
        if matches!(s, State::Delivered) { continue; }
        if let State::Batch { members, .. } = &s {
            for (seq, _) in members { out.insert(*seq); }
        }
        if let Some(rest) = k.strip_prefix("gpt:").or_else(|| k.strip_prefix("muse:")) {
            if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) { return Err("state id parse failed".into()); }
            out.insert(rest.parse::<u64>().map_err(|_| "state id parse failed")?);
        } else if matches!(k, "batch:gpt" | "batch:muse") {
        } else if let Some(ts) = k.strip_prefix("nudge:gpt:").or_else(|| k.strip_prefix("nudge:muse:")) {
            if ts.is_empty() || !ts.bytes().all(|b| b.is_ascii_digit()) || ts.parse::<u64>().is_err() {
                return Err("state nudge timestamp parse failed".into());
            }
        } else {
            return Err("unknown state id".into());
        }
    }
    Ok(out)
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
            message_id: None,
            fingerprint: None,
            stage: None,
            attempts: 0,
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
    let message_id = || v["message_id"].as_str()
        .filter(|s| !s.is_empty()).map(str::to_owned);
    let fingerprint = || v["fingerprint"].as_str()
        .filter(|s| !s.is_empty()).map(str::to_owned);
    let attempts = v["attempts"].as_u64().unwrap_or(0) as u32;
    let stage = || v["stage"].as_str()
        .filter(|s| matches!(*s, "readback" | "write_pending" | "maybe_submitted"))
        .map(str::to_owned);
    match v["state"].as_str()? {
        "attempting" => {
            // Restart in-flight: complete persisted proof (recovery
            // attempt) -> Recoverable, gated by fresh scan + exact
            // draft before any press. Incomplete (normal send: no
            // proof persisted) -> Unknown retaining partial fields;
            // load() then checks the sender proof file on disk.
            let started = v["attempt_started_at_ms"].as_u64().unwrap_or(now);
            match (session(), message_id(), fingerprint(), stage()) {
                // Complete proof but crash may be after the sender
                // persisted maybe_submitted + pressed: decode to
                // Unknown; restore_proof_file merges the LATEST
                // proof-file stage (missing/conflict = reconcile).
                (Some(session), Some(message_id), Some(fingerprint), Some(stage)) =>
                    Some(State::Unknown {
                        before: before()?,
                        first_unknown_ms: started,
                        reason: "restart_attempting".into(),
                        session: Some(session),
                        message_id: Some(message_id),
                        fingerprint: Some(fingerprint),
                        stage: Some(stage),
                        attempts,
                    }),
                (session, message_id, fingerprint, stage) =>
                    Some(State::Unknown {
                        before: before()?,
                        first_unknown_ms: started,
                        reason: "restart_attempting".into(),
                        session,
                        message_id,
                        fingerprint,
                        stage,
                        attempts,
                    }),
            }
        }
        "unknown" => Some(State::Unknown {
            before: before()?,
            first_unknown_ms: v["first_unknown_at_ms"].as_u64().unwrap_or(now),
            reason: v["reason"].as_str().unwrap_or_default().into(),
            session: session(),
            message_id: message_id(),
            fingerprint: fingerprint(),
            stage: stage(),
            attempts,
        }),
        "parked" => Some(State::Parked {
            before: before()?,
            first_unknown_ms: v["first_unknown_at_ms"].as_u64().unwrap_or(now),
            reason: v["reason"].as_str().unwrap_or_default().into(),
            ack_confirmed: v["ack_confirmed"].as_bool().unwrap_or(false),
            session: session(),
            message_id: message_id(),
            fingerprint: fingerprint(),
            stage: stage(),
            attempts,
        }),
        "recoverable" => {
            let (Some(session), Some(message_id), Some(fingerprint), Some(stage)) = (
                v["session"].as_str().filter(|s| !s.is_empty()),
                v["message_id"].as_str().filter(|s| !s.is_empty()),
                v["fingerprint"].as_str().filter(|s| !s.is_empty()),
                v["stage"].as_str().filter(|s| matches!(*s, "readback" | "write_pending" | "maybe_submitted")),
            ) else {
                // Proof lost: reconcile only, never resubmit.
                return Some(State::Unknown {
                    before: before()?,
                    first_unknown_ms: now,
                    reason: "recoverable_proof_missing".into(),
                    session: session(),
                    message_id: message_id(),
                    fingerprint: fingerprint(),
                    stage: stage(),
                    attempts,
                });
            };
            Some(State::Recoverable {
                before: before()?,
                started_ms: v["attempt_started_at_ms"].as_u64().unwrap_or(now),
                session: session.into(),
                message_id: message_id.into(),
                fingerprint: fingerprint.into(),
                stage: stage.into(),
                reason: v["reason"].as_str().unwrap_or_default().into(),
                attempts,
            })
        }
        "failed" => Some(State::Failed {
            attempts: if v["reason"].as_str()==Some("foreign_draft_wait") && v.get("draft_probes").is_none() {0} else {v["attempts"].as_u64().unwrap_or(0) as u32},
            reason: v["reason"].as_str().unwrap_or_default().into(),
            draft_probes: v["draft_probes"].as_u64().unwrap_or(0) as u32,
        }),
        "clear_intent" => Some(State::ClearIntent {
            stream: v["stream"].as_str()?.into(),
            created: v["created"].as_str()?.into(),
        }),
        "batch" => Some(State::Batch {
            created: v["created"].as_str()?.into(),
            cutoff: v["cutoff"].as_u64()?,
            members: serde_json::from_value(v["members"].clone()).ok()?,
            merged_fingerprint: v["merged_fingerprint"].as_str()?.into(),
            before: before()?,
            stage: v["stage"].as_str()?.into(),
            cursor: v["cursor"].as_u64()? as usize,
            started_ms: v["started_ms"].as_u64().unwrap_or(now),
            reason: v["reason"].as_str().unwrap_or_default().into(),
            attempts: v["attempts"].as_u64().unwrap_or(0) as u32,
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
        State::Batch { .. } => "batch",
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
    /// 3.11: existing Factory/SQLx handle (same instance as
    /// task API); None = task eligibility unavailable, reply
    /// nudge and all other modules unaffected.
    factory: Mutex<Option<crate::factory::Factory>>,
    /// 0115: last gate-exception Sender entry per target.
    gate_exception_last: Mutex<HashMap<String,u64>>,
    /// 3.12B: (head_seq, since_ms) actually blocked per target.
    blocked_head: Mutex<HashMap<String,(u64,u64)>>,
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
                                // 0115: Attempting lacking proof
                                // fields decoded to Unknown above;
                                // a valid sender proof file on
                                // disk restores Recoverable here.
                                let s = Self::restore_proof_file(
                                    &state_file, k, s);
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
        } else {
            // 0115 proof lifecycle on load: delete proof files for
            // terminal/absent ids; live Unknown/Recoverable keep
            // theirs for runtime/restart recovery. Never touch
            // files that do not match this state file's prefix.
            let prefix = format!("{}.proof-",
                                 state_file.display());
            if let Some(dir) = state_file.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .or(Some(Path::new("."))) {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for e in entries.flatten() {
                        let path = e.path();
                        let name = path.to_string_lossy().into_owned();
                        if !name.starts_with(&prefix)
                            || !name.ends_with(".json") { continue; }
                        let live = states.iter().any(|(id, s)|
                            proof_file_path(&state_file, id) == path && Self::keep_proof(Some(s)));
                        if !live { let _ = std::fs::remove_file(&path); }
                    }
                }
            }
        }
        Self {
            states: Mutex::new(states),
            state_file,
            load_failed,
            pending_sends: Mutex::new(HashMap::new()),
            awaiting_reply: Mutex::new(None),
            last_nudge_ms: Mutex::new(HashMap::new()),
            factory: Mutex::new(None),
            gate_exception_last: Mutex::new(HashMap::new()),
            blocked_head: Mutex::new(HashMap::new()),
        }
    }
    fn proof_file(&self, id: &str) -> PathBuf {
        proof_file_path(&self.state_file, id)
    }
    /// 0115 restart restore: Unknown (incl. decoded Attempting
    /// lacking proof fields) with a valid proof file -> Recoverable.
    /// Parked is never converted: no blind replay of historical
    /// Parked, proof-less or exhausted. Adopted fingerprint is
    /// bound against the real body in deliver_one before any press;
    /// any retained session/id/fingerprint must agree with the file.
    fn restore_proof_file(state_file: &Path, id: &str, state: State)
                          -> State {
        if !id.starts_with("gpt:") {
            return state;
        }
        match state {
            State::Unknown { before, first_unknown_ms, reason, session,
                             message_id, fingerprint, stage, attempts } => {
                let proof = read_proof_file(
                    &proof_file_path(state_file, id), id,
                    fingerprint.as_deref());
                match proof {
                    Some(p)
                        if session.as_deref()
                               .map_or(true, |s| s == p.session.as_str())
                           && message_id.as_deref()
                               .map_or(true, |m| m == p.message_id.as_str()) => {
                        // Latest stage wins over retained stage.
                        let stage = if stage.as_deref()
                                == Some("maybe_submitted") {
                            "maybe_submitted".into()
                        } else { p.stage };
                        State::Recoverable {
                            before,
                            started_ms: first_unknown_ms,
                            session: p.session,
                            message_id: p.message_id,
                            fingerprint: p.fingerprint,
                            stage,
                            reason,
                            attempts,
                        }
                    }
                    // Retained credential but proof file missing/
                    // conflicting: latest stage unprovable, the
                    // attempt may have pressed -> reconcile-only.
                    _ if session.is_some() && message_id.is_some()
                        && fingerprint.is_some() =>
                        State::Unknown {
                            before, first_unknown_ms, reason, session,
                            message_id, fingerprint,
                            stage: Some("maybe_submitted".into()),
                            attempts,
                        },
                    _ => State::Unknown {
                        before, first_unknown_ms, reason, session,
                        message_id, fingerprint, stage, attempts,
                    },
                }
            }
            State::Recoverable { before, started_ms, session,
                                 message_id, fingerprint, stage,
                                 reason, attempts } => {
                // Persisted Recoverable must also merge the latest
                // proof-file stage; missing/conflict downgrades.
                let proof = read_proof_file(
                    &proof_file_path(state_file, id), id,
                    Some(&fingerprint));
                match proof {
                    Some(p) if p.session == session
                        && p.message_id == message_id => {
                        let stage = if stage == "maybe_submitted"
                            || p.stage == "maybe_submitted" {
                            "maybe_submitted".into()
                        } else { p.stage };
                        State::Recoverable {
                            before, started_ms, session, message_id,
                            fingerprint, stage, reason, attempts,
                        }
                    }
                    _ => State::Unknown {
                        before, first_unknown_ms: started_ms, reason,
                        session: Some(session),
                        message_id: Some(message_id),
                        fingerprint: Some(fingerprint),
                        stage: Some("maybe_submitted".into()),
                        attempts,
                    },
                }
            }
            other => other,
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
    fn keep_proof(state: Option<&State>) -> bool {
        match state {
            Some(State::Parked { ack_confirmed, reason, stage, .. }) => {
                // A JetStream ACK releases the queue, not the editor. Keep
                // unresolved evidence across restart without replaying Parked.
                !*ack_confirmed || (stage.is_some() && matches!(reason.as_str(),
                    "clear_unresolved" | "write_pending_unresolved" | "maybe_submitted_unconfirmed"))
            }
            Some(State::Unknown { .. } | State::Attempting { .. }
                | State::Recoverable { .. } | State::Batch { .. }) => true,
            _ => false,
        }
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
        // A failed prewrite can still have a pending credential. Leave
        // nonterminal states untouched until the next bound recovery.
        let terminal = matches!(state.as_ref(),
            None | Some(State::Delivered | State::Parked { ack_confirmed: true, .. }))
            && !Self::keep_proof(state.as_ref());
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
        if terminal {
            let p = self.proof_file(id);
            let existed = p.exists();
            let removed = std::fs::remove_file(&p).is_ok();
            eprintln!("proof_delete reason=terminal_commit existed={existed} removed={removed} message_id={id}");
            let _ = std::fs::remove_file(
                PathBuf::from(format!("{}.tmp", p.display())));
        }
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
        guard: crate::collaboration::Guard,
    ) -> Option<SendOutcome> {
        if self.send_still_running(target) {
            return None;
        }
        if proof.as_ref().is_some_and(|p| p.stage == "maybe_submitted")
            && !claim_recovery_press(&self.state_file, id) {
            return Some(SendOutcome::Unknown("recovery_press_used".into()));
        }
        let send_guard = guard;
        let (g, m, body, before) = (gpt.clone(), muse.clone(), body.to_string(), before.to_vec());
        let is_gpt = target == "gpt";
        // Nudge reuses proof mechanism: own draft is provable and
        // cleanable, never foreign/user draft.
        let proof_file = if is_gpt { Some(self.proof_file(id)) } else { None };
        let id_owned = id.to_string();
        let target_owned = target.to_string();
        let mut handle = tokio::task::spawn_blocking(move || {
            let _send_guard = send_guard;
            if let Some(t) = crate::telemetry::global() {
                let nudge = id_owned.starts_with("nudge:");
                t.record(if nudge { "nudge_attempt" } else { "attempt" }, "runtime", Some(&target_owned), Some(&id_owned), None);
                t.recent_upsert(&id_owned, &target_owned, if nudge { "nudge" } else { "normal" }, "attempting", &body, None);
            }
            let outcome = if is_gpt {
                g.send_recover_proof(&body, &before, &id_owned,
                                     proof.as_ref(), proof_file.as_deref())
            } else {
                m.send(&body, &before)
            };
            // Nudge own-draft cleanup: only readback-stage proof
            // (provably unsubmitted) authorizes clear; maybe stage
            // is reconcile-only. Foreign draft never touched.
            if is_gpt && id_owned.starts_with("nudge:")
                && !matches!(outcome, SendOutcome::Delivered(_)) {
                if let Some(pf) = &proof_file {
                    if let Some(p) = crate::gpt_adapter::read_proof_file(pf, &id_owned, Some(&crate::gpt_adapter::body_fingerprint(&body))) {
                        if p.stage == "readback" {
                            let _ = g.clear_own_draft(&body, &before, &id_owned, &p);
                            let _ = std::fs::remove_file(pf);
                        }
                    }
                }
            }
            if let SendOutcome::Failed(reason)=&outcome { if reason.contains("prewrite_code=34") { if let Some(t)=crate::telemetry::global() { t.record("draft_blocked", "runtime", Some(&target_owned), Some(&id_owned), Some("draft_blocked")); } }
                if let Some(t) = crate::telemetry::global() {
                    // Wait/Unavailable/retryable Message are not
                    // final failures; parked/unknown count once.
                    let _ = classify_failed(reason);
                    let kind = if id_owned.starts_with("nudge:") { "nudge_waiting" } else { "waiting" };
                    t.record(kind, "runtime", Some(&target_owned), Some(&id_owned), Some(reason));
                    t.recent_state(&id_owned, "waiting", Some(reason));
                }
            }
            outcome
        });
        match tokio::time::timeout(Duration::from_secs(SEND_WAIT_SECS), &mut handle).await {
            Ok(Ok(outcome)) => Some(outcome),
            Ok(Err(e)) => Some(SendOutcome::Unknown(format!("send_join:{e}"))),
            Err(_) => match tokio::time::timeout(Duration::from_secs(SEND_REAP_SECS), &mut handle).await {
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
    // 0118 display-only mirror of existing nudge state into
    // telemetry; never influences gating, sending or recovery.
    fn project_nudge(&self, f: impl FnOnce(&mut crate::telemetry::NudgeStatus)) {
        if let Some(t) = crate::telemetry::global() {
            t.nudge_update(f);
        }
    }
    /// Normal delivered (incl. Unknown reconciliation) activates
    /// the receiver as awaiting-reply nudge object (1.6.2/1.6.3).
    fn note_delivered(&self, target: &str) {
        *self.awaiting_reply.lock().expect("awaiting lock") = Some(target.to_string());
        let target = target.to_string();
        self.project_nudge(|n| {
            n.awaiting = Some(target);
            n.stop_reason = None;
        });
    }
    /// A new legal frame from an agent is its reply: clears it as
    /// awaiting object even if the peer queue is still backlogged.
    fn note_legal_reply(&self, source: &str) {
        let mut awaiting = self.awaiting_reply.lock().expect("awaiting lock");
        if awaiting.as_deref() == Some(source) {
            *awaiting = None;
            drop(awaiting);
            self.project_nudge(|n| {
                n.awaiting = None;
                n.stage = Some("standby".into());
                n.stop_reason = Some("legal_reply".into());
                if n.consecutive_failures.is_some() {
                    n.consecutive_failures = Some(0);
                }
            });
        }
    }
    fn nudge_unknown_blocking(&self, target: &str, now: u64) -> bool {
        if self.send_still_running(target) {
            return true;
        }
        self.states
            .lock()
            .expect("states lock")
            .iter()
            .any(|(id, s)| {
                if !id.starts_with(&format!("{target}:")) {
                    return false;
                }
                let since = match s {
                    State::Unknown { first_unknown_ms, .. } =>
                        Some(*first_unknown_ms),
                    State::Attempting { started_ms, .. } =>
                        Some(*started_ms),
                    _ => None,
                };
                since.is_some_and(|t| !unknown_expired(t, now))
            })
    }
    pub fn set_factory(&self, f: crate::factory::Factory) {
        *self.factory.lock().expect("factory lock") = Some(f);
    }
    fn reply_eligible(&self, target: &str) -> bool {
        self.awaiting_reply.lock().expect("awaiting lock").as_deref() == Some(target)
    }
    /// 3.11 eligibility reason: "reply" | "task" | "none".
    /// Task lookup is short bounded async via existing Factory;
    /// any failure/timeout = no task eligibility only.
    async fn nudge_eligibility(&self, target: &str) -> &'static str {
        if self.reply_eligible(target) { return "reply"; }
        let factory = self.factory.lock().expect("factory lock").clone();
        if let Some(f) = factory {
            let got = tokio::time::timeout(
                Duration::from_secs(2), f.current_task_assignee()).await;
            if let Ok(Some(a)) = got {
                if a == target { return "task"; }
            }
        }
        "none"
    }
    fn nudge_eligible(&self, target: &str) -> bool {
        self.reply_eligible(target)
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
    fn reconcile_acked(&self, turns: &[Turn]) {
        let ids: Vec<String> = self.states.lock().unwrap().iter().filter(|(id,st)| id.starts_with("gpt:") && matches!(st, State::Recoverable{..}|State::Parked{ack_confirmed:true,..})).map(|(id,_)|id.clone()).collect();
        for id in ids {
            let Some(proof)=read_proof_file(&self.proof_file(&id),&id,None) else {continue};
            let Some(body)=proof.body.clone() else {continue};
            let before: Vec<Turn> = proof.pre_submit_users.iter().map(|t|Turn{role:"user".into(),text:t.clone()}).collect();
            if reconcile_confirm_proof(&proof,&(Some(proof.session.clone()),turns.to_vec()),&before,&body) {
                if self.commit(&id,Some(State::Delivered)) { eprintln!("reconcile_acked delivered id={id}"); } else { eprintln!("reconcile_acked persist_failed id={id}"); }
            }
        }
    }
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
        // Per-target snapshot-published notify (same mechanism):
        // patrol idx wakes deliver idx -- gpt on history publish,
        // muse on watch sample -- so Sender never waits a whole
        // heartbeat for a snapshot that is already valid+fresh.
        let watch_notify = [
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        ];
        for (idx, agent) in [Agent::Gpt, Agent::Muse].into_iter().enumerate() {
            let (rt, hb, gpt, muse, ch, snap, token, watch_notify) = (
                self.clone(),
                hb.clone(),
                gpt.clone(),
                muse.clone(),
                ch.clone(),
                snapshots[idx].clone(),
                token.clone(),
                watch_notify[idx].clone(),
            );
            let data_dir = data_dir.clone();
            handles.push(tokio::spawn(async move {
                let mut patrol = Patrol::new(data_dir);
                let mut pending_read: Option<
                    PendingWorker<Result<Vec<Turn>, String>>> = None;
                let mut pending_watch: Option<PendingWorker<
                    crate::gpt_adapter::AdapterState>> = None;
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
                    let patrol_start = std::time::Instant::now();
                    if crate::collaboration::is_stopped() { continue; }
                    if agent == Agent::Muse {
                        // Old state unusable from before this cycle's
                        // history read until the new watch sample.
                        snap.lock().unwrap().mark_state_pending();
                    }
                    // PR74: release only after real finish+reap;
                    // never abort a started blocking worker.
                    reap_pending_worker(
                        &mut pending_read,
                        &format!("read source={}", agent.subject()),
                    ).await;
                    let read = if pending_read.is_some() {
                        // Previous read still running: do not start
                        // another; not a real read result (unknown).
                        Err("read_unknown:read_pending".into())
                    } else {
                        let (g, m) = (gpt.clone(), muse.clone());
                        let Some(read_guard) = crate::collaboration::enter() else {
                            continue;
                        };
                        let mut read_handle = tokio::task::spawn_blocking(move || { let _guard = read_guard; match agent {
                            // 0116: encode the classified outcome;
                            // tick_source treats any Err alike, so
                            // PM capture/send/gates are unchanged.
                            Agent::Gpt => g.read_session_classified()
                                .map_err(|o| match o {
                                    crate::gpt_adapter::ReadOutcome::Busy =>
                                        "read_busy".into(),
                                    crate::gpt_adapter::ReadOutcome::Failure(r) =>
                                        format!("read_fail:{r}"),
                                    crate::gpt_adapter::ReadOutcome::Unknown(r) =>
                                        format!("read_unknown:{r}"),
                                }),
                            Agent::Muse => m.history()
                                .map_err(|e| format!("read_fail:history_{e}")),
                        } });
                        match tokio::time::timeout(Duration::from_secs(5), &mut read_handle).await {
                            Ok(Ok(r)) => r,
                            // Blocking read task itself failed (panic):
                            // executed read, clear failure.
                            Ok(Err(e)) => Err(format!("read_fail:read_join:{e}")),
                            Err(_) => {
                                let _ =
                                    tokio::time::timeout(Duration::from_secs(5), &mut read_handle)
                                        .await;
                                if !read_handle.is_finished() {
                                    pending_read = Some(
                                        PendingWorker::new(read_handle));
                                }
                                // This executed read exceeded its
                                // deadline: count ONE real failure.
                                // Later cycles hit read_pending
                                // (unknown) and never re-count it.
                                Err("read_fail:read_timeout".into())
                            }
                        }
                    };
                    let read_ok = read.as_ref().is_ok_and(|turns| !turns.is_empty());
                    let read_err_kind = match &read {
                        Err(e) => e.clone(),
                        Ok(_) => String::new(),
                    };
                    let source_session = if agent == Agent::Muse { Some(muse.session_id.as_str()) } else { None };
                    // Publish the snapshot immediately on read
                    // completion; consumer_info below is telemetry
                    // only and must not delay publication (fresh
                    // window has zero margin vs patrol period).
                    let gpt_turns = if agent==Agent::Gpt { read.as_ref().ok().cloned() } else { None }; let capture = patrol.tick_source(agent, source_session, read, &ch, &snap).await;
                    if let Some(t) = crate::telemetry::global() { t.patrol_ms(agent.subject(), patrol_start.elapsed().as_millis() as u64); }
                    if agent == Agent::Gpt && read_ok {
                        // Wake gpt deliver now: gate sees age~0
                        // instead of next-heartbeat phase delay.
                        // Never notify on invalidate/busy: gate
                        // would fail; heartbeat still drives the
                        // gate-exception/batch timing.
                        watch_notify.notify_one(); if let Some(t)=&gpt_turns { rt.reconcile_acked(t); }
                    }
                    let info = ch.consumer_info(agent.other().subject()).await;
                    if let Some(t) = crate::telemetry::global() {
                        t.channel(agent.other().subject(), info);
                    }
                    if info.is_none() {
                        eprintln!("channel degraded target={}", agent.other().subject());
                    }
                    if agent == Agent::Muse && read_ok {
                        // Finite watch sample after history publish.
                        // History and watch are independent: each
                        // has its own fixed timeout and neither
                        // deducts from the other (no shared cycle
                        // budget, no remaining-time calculation).
                        // Forwarding first; no cross-cycle watch
                        // overlap. Until it lands the old state
                        // is unusable.
                        reap_pending_worker(
                            &mut pending_watch,
                            "watch source=muse",
                        ).await;
                        let state = if pending_watch.is_some() {
                            // Previous watch still running:
                            // Unknown, never overlap a second one.
                            crate::gpt_adapter::AdapterState::Unknown
                        } else {
                            let m = muse.clone();
                            let Some(watch_guard) = crate::collaboration::enter() else {
                                snap.lock().unwrap().observe_state(
                                    crate::gpt_adapter::AdapterState::Unknown, now_ms());
                                watch_notify.notify_one();
                                continue;
                            };
                            let mut watch_handle =
                                tokio::task::spawn_blocking(move || {
                                    let _guard = watch_guard;
                                    m.watch_state()
                                });
                            // Single watch timeout: the same fixed
                            // bound the adapter enforces on the
                            // subprocess, independent of how long
                            // history took this cycle.
                            match tokio::time::timeout(
                                Duration::from_secs(WATCH_TIMEOUT_SECS),
                                &mut watch_handle,
                            )
                            .await
                            {
                                Ok(Ok(s)) => s,
                                _ => {
                                    if !watch_handle.is_finished() {
                                        pending_watch = Some(
                                            PendingWorker::new(watch_handle));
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
                        // 0116: record the classified real result.
                        // Busy/unknown leave consecutive_read_fail
                        // unchanged; empty history is a real failure.
                        let (kind, reason) = if read_ok {
                            ("patrol_ok", None)
                        } else {
                            match read_err_kind.as_str() {
                                "read_busy" => ("patrol_busy", Some("busy")),
                                s if s.starts_with("read_unknown:") =>
                                    ("patrol_unknown",
                                     Some(&s["read_unknown:".len()..])),
                                s if s.starts_with("read_unknown") =>
                                    ("patrol_unknown", Some("read_pending")),
                                s if s.starts_with("read_fail:") =>
                                    ("patrol_fail", Some(&s["read_fail:".len()..])),
                                _ => ("patrol_fail", Some("empty_history")),
                            }
                        };
                        t.record(kind, "patrol", Some(agent.subject()), None, reason);
                        t.agent_snapshot(agent.subject(), valid, observed, changed);
                    }
                    if capture.published > 0 {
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
                watch_notify[idx].clone(),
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
                        _ = watch_notify.notified() => {
                            watch_wake = true;
                        }
                    }
                    if !watch_wake {
                        done += 1;
                    }
                    if crate::collaboration::is_stopped() { continue; }
                    // Drain what is ready this tick; each step bounded.
                    // Normal messages always before any nudge.
                    let mut idle = false;
                    for _ in 0..16 {
                        let Some(_op_guard) = crate::collaboration::enter() else { break; };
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
                    let nudge_guard = if idle && (target != "muse" || watch_wake) {
                        crate::collaboration::enter()
                    } else { None };
                    if nudge_guard.is_some() {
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
                State::Attempting { before, started_ms, session, .. } =>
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
                        message_id: None,
                        fingerprint: None,
                        stage: None,
                        attempts: 0,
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
    /// Synchronous final nudge gate. The caller must clone the
    /// latest Snapshot and read `now` AFTER every await (final
    /// eligibility recheck and consumer query); this decision
    /// and the subsequent intent persist must not be separated
    /// by an await, or Busy/new content/staleness arising during
    /// the wait would be decided on expired data.
    fn nudge_gate_allows(
        target: &str,
        snap: &Snapshot,
        now: u64,
        heartbeat_ms: u64,
        pending: bool,
        unknown: bool,
        last_nudge: u64,
    ) -> bool {
        now.saturating_sub(last_nudge) >= 30_000
            && crate::nudge::should_nudge(
                true,
                snap.valid,
                snap.fresh(now, heartbeat_ms),
                now,
                // Nudge needs BOTH content-stable and
                // continuous-idle for 30s.
                snap.last_changed_at_ms.max(snap.idle_since_ms),
                pending,
                unknown,
                target != "muse"
                    || (snap.agent_state == crate::gpt_adapter::AdapterState::Idle
                        && now.saturating_sub(snap.state_observed_at_ms) <= heartbeat_ms),
            )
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
        if crate::collaboration::is_stopped() { return; }
        let enabled = std::env::var("BRIDGE_PM_NUDGE").as_deref() == Ok("1");
        if !enabled {
            eprintln!("nudge {target} outcome Waiting reason=disabled");
            self.project_nudge(|n| {
                n.enabled = Some(false);
                n.stage = Some("disabled".into());
                n.stop_reason = Some("disabled".into());
            });
            return;
        }
        let eligibility = self.nudge_eligibility(target).await;
        if eligibility == "none" {
            let awaiting = self.awaiting_reply.lock()
                .expect("awaiting lock").clone();
            eprintln!("nudge {target} outcome Waiting reason=not_eligible eligibility=none awaiting={awaiting:?}");
            self.project_nudge(|n| {
                n.enabled = Some(true);
                // The other direction may be the awaiting one;
                // never overwrite its waiting projection.
                if n.awaiting.is_none()
                    || n.awaiting.as_deref() == Some(target) {
                    n.eligibility = Some("none".into());
                    n.stage = Some("standby".into());
                    n.stop_reason = Some("not_eligible".into());
                }
            });
            return;
        }
        // Consumer network query first; its pending value is
        // refreshed after the eligibility wait below and only
        // the refreshed value reaches the gates.
        let _pending_before_eligibility = match ch.consumer_info(target).await {
            Some((p, a)) => p + a > 0,
            None => true,
        };
        // 3.11 final eligibility recheck: after the consumer
        // network query, but BEFORE the latest snapshot/now and
        // every safety gate. This bounded await must never be
        // followed by a decision on a snapshot taken before it.
        let eligibility = self.nudge_eligibility(target).await;
        if eligibility == "none" {
            eprintln!("nudge {target} outcome Waiting reason=eligibility_lost eligibility=none");
            self.project_nudge(|n| {
                n.enabled = Some(true);
                n.eligibility = Some("none".into());
                n.stage = Some("standby".into());
                n.stop_reason = Some("eligibility_lost".into());
            });
            return;
        }
        // Normal priority is re-read after the eligibility wait
        // so pending is not expired data either.
        let pending = match ch.consumer_info(target).await {
            Some((p, a)) => p + a > 0,
            None => true,
        };
        // Latest snapshot and time, after ALL awaits. From here
        // to persisting the intent there is no await.
        let snap = snapshot.lock().expect("snapshot lock").clone();
        let now = now_ms();
        if self.nudge_intent_blocking(target, &snap, heartbeat_ms) {
            eprintln!("nudge {target} outcome Waiting reason=intent_blocking");
            let (target_owned, eligibility_owned) =
                (target.to_string(), eligibility.to_string());
            self.project_nudge(|n| {
                n.enabled = Some(true);
                n.awaiting = Some(target_owned);
                n.eligibility = Some(eligibility_owned);
                n.stage = Some("waiting".into());
                n.stop_reason = Some("intent_blocking".into());
            });
            return;
        }
        let unknown = self.nudge_unknown_blocking(target, now);
        let last_nudge = self
            .last_nudge_ms
            .lock()
            .expect("nudge lock")
            .get(target)
            .copied()
            .unwrap_or(0);
        if !Self::nudge_gate_allows(
            target, &snap, now, heartbeat_ms, pending, unknown, last_nudge,
        ) {
            eprintln!("nudge {target} outcome Waiting reason=gate valid={} fresh={} stable_ms={} pending={pending} unknown={unknown} agent_state={:?} state_age_ms={} since_last_nudge_ms={}",
                snap.valid, snap.fresh(now, heartbeat_ms),
                now.saturating_sub(snap.last_changed_at_ms),
                snap.agent_state,
                now.saturating_sub(snap.state_observed_at_ms),
                now.saturating_sub(last_nudge));
            let (target_owned, eligibility_owned) =
                (target.to_string(), eligibility.to_string());
            let idle_since =
                snap.last_changed_at_ms.max(snap.idle_since_ms) as i64;
            let gate_reason = if pending {
                "pending"
            } else if unknown {
                "unknown_blocking"
            } else if target == "muse"
                && snap.agent_state != crate::gpt_adapter::AdapterState::Idle {
                "agent_busy"
            } else {
                "idle_timing"
            };
            self.project_nudge(|n| {
                n.enabled = Some(true);
                n.awaiting = Some(target_owned);
                n.eligibility = Some(eligibility_owned);
                n.stage = Some("waiting".into());
                n.idle_since_ms = Some(idle_since);
                n.stop_reason = Some(gate_reason.into());
            });
            return;
        }
        // No await since the latest snapshot/gates above:
        // persist the intent on exactly the state just checked.
        if self.send_still_running(target) { return; }
        let Some(send_guard) = crate::collaboration::enter() else { return; };
        let before = snap.turns.clone();
        let id = format!("nudge:{target}:{now}");
        if !self.commit(
            &id,
            Some(State::Attempting {
                before: before.clone(),
                started_ms: now,
                session: None,
                message_id: None,
                fingerprint: None,
                stage: None,
                attempts: 0,
            }),
        ) {
            eprintln!("nudge persist failed target={target}");
            return;
        }
        self.last_nudge_ms
            .lock()
            .expect("nudge lock")
            .insert(target.to_string(), now);
        let Some(outcome) = self.send_bounded(&id, target, "继续", &before, gpt, muse, None, send_guard).await else {
            return;
        };
        eprintln!("nudge {target} outcome={outcome:?} eligibility={eligibility}");
        {
            let (outcome_name, reason) = match &outcome {
                SendOutcome::Delivered(_) => ("delivered", None),
                SendOutcome::Unknown(r) =>
                    ("unknown", Some(r.chars().take(120).collect::<String>())),
                SendOutcome::Failed(r) =>
                    ("failed", Some(r.chars().take(120).collect::<String>())),
                SendOutcome::Recoverable(_) => ("recoverable", None),
            };
            let (target_owned, eligibility_owned) =
                (target.to_string(), eligibility.to_string());
            self.project_nudge(|n| {
                n.enabled = Some(true);
                n.awaiting = Some(target_owned);
                n.eligibility = Some(eligibility_owned);
                // F01: stage reflects the outcome itself; a failed
                // send is never projected as in-progress "sent".
                n.stage = Some(match outcome_name {
                    "delivered" => "sent",
                    "unknown" => "unknown",
                    _ => "failed",
                }.into());
                // F02: real consecutive failure count from outcomes.
                // Unknown preserves the known count (or its
                // unavailability); never converts None to 0.
                n.consecutive_failures = match outcome_name {
                    "delivered" => Some(0),
                    "unknown" => n.consecutive_failures,
                    _ => Some(n.consecutive_failures.unwrap_or(0) + 1),
                };
                n.last_outcome = Some(outcome_name.into());
                n.last_outcome_at_ms = Some(now_ms() as i64);
                n.last_reason = reason;
                n.stop_reason = None;
            });
        }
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
                        message_id: None,
                        fingerprint: None,
                        stage: None,
                        attempts: 0,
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
    /// 0115 A supplement: ONE Parked ACK closing for every
    /// terminal isolation branch. Persist Parked first, then
    /// double_ack; only on ACK success persist ack_confirmed=true
    /// (still Parked, never Delivered/replay). Persist failure is
    /// an explicit Error, never reported as success.
    async fn park_and_ack(&self, msg: &async_nats::jetstream::Message,
                          target: &str, id: &str, seq: u64,
                          parked: State) -> DeliverResult {
        let reason = match &parked {
            State::Parked { reason, .. } => reason.clone(),
            _ => return DeliverResult::Error("park_not_parked".into()),
        };
        let started = std::time::Instant::now();
        if !self.commit(id, Some(parked)) {
            eprintln!("deliver {target} seq={seq} outcome Error reason=persist_parked ack=not_attempted duration_ms={}", started.elapsed().as_millis());
            return DeliverResult::Error("persist_parked".into());
        }
        eprintln!("deliver {target} seq={seq} outcome Parked reason={reason}");
        if !Self::ack(msg, target, id).await {
            eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed_after_park ack=failed duration_ms={}", started.elapsed().as_millis());
            return DeliverResult::Waiting;
        }
        eprintln!("deliver {target} seq={seq} parked_ack ack=ok duration_ms={}", started.elapsed().as_millis());
        if let Some(State::Parked { before, first_unknown_ms, reason,
            session, message_id, fingerprint, stage, attempts, .. })
            = self.state_of(id) {
            if !self.commit(id, Some(State::Parked {
                before, first_unknown_ms, reason, ack_confirmed: true,
                session, message_id, fingerprint, stage, attempts })) {
                eprintln!("deliver {target} seq={seq} outcome Error reason=persist_parked_ack ack=ok persist=failed duration_ms={}", started.elapsed().as_millis());
                return DeliverResult::Error("persist_parked_ack".into());
            }
        } else {
            eprintln!("deliver {target} seq={seq} outcome Error reason=parked_state_lost ack=ok persist=failed duration_ms={}", started.elapsed().as_millis());
            return DeliverResult::Error("parked_state_lost".into());
        }
        eprintln!("deliver {target} seq={seq} parked_ack ack=ok persist=ok duration_ms={}", started.elapsed().as_millis());
        DeliverResult::Done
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
    fn note_blocked(&self,target:&str,seq:u64){
        let mut m=self.blocked_head.lock().unwrap();
        let e=m.entry(target.to_string()).or_insert((seq,now_ms()));
        if e.0!=seq { *e=(seq,now_ms()); }
    }
    fn blocked_due(&self,target:&str,seq:u64)->bool{
        self.blocked_head.lock().unwrap().get(target)
            .is_some_and(|(s,since)| *s==seq
                && now_ms().saturating_sub(*since)>=BATCH_BLOCKED_MS)
    }
    fn clear_blocked(&self,target:&str){
        self.blocked_head.lock().unwrap().remove(target);
    }
    /// 3.12B batch head handling. Some(result) = batch owns the
    /// head this patrol. ACKs in member order only after
    /// persisted Delivered (acking) or persisted Parked
    /// (parking); never resends the merged body.
    async fn deliver_batch_head(&self,ch:&Channel,
        gpt:&Arc<GptAdapter>,target:&str,seq:u64,body:&str,
        msg:&async_nats::jetstream::Message,
        snapshot:&Arc<Mutex<Snapshot>>,heartbeat_ms:u64)
        -> Option<DeliverResult> {
        let bid=batch_id(target);
        let Some(State::Batch{created,cutoff,members,
            merged_fingerprint,before,stage,cursor,started_ms,
            reason,attempts})
            =self.state_of(&bid) else { return None; };
        if stage=="acking" || stage=="parking" {
            let Some((mseq,mfp))=members.get(cursor) else {
                self.commit(&bid,None); self.clear_blocked(target);
                return Some(DeliverResult::Done);
            };
            if seq!=*mseq || body_fingerprint(body)!=*mfp {
                // Crash after ACK before cursor persist: FIFO
                // delivery of a later member proves prior ACKs.
                if let Some(pos)=members.iter().position(|(s2,f2)|
                    *s2==seq && *f2==body_fingerprint(body)) {
                    if pos>cursor && self.commit(&bid,Some(State::Batch{
                        created:created.clone(),cutoff,
                        members:members.clone(),
                        merged_fingerprint:merged_fingerprint.clone(),
                        before:before.clone(),stage:stage.clone(),
                        cursor:pos,started_ms,
                        reason:reason.clone(),attempts})) {
                        return Some(DeliverResult::Waiting);
                    }
                }
                eprintln!("deliver {target} seq={seq} outcome Waiting reason=batch_ack_mismatch expect={mseq} cursor={cursor}");
                return Some(DeliverResult::Waiting);
            }
            if stage=="parking" {
                // Reuse Parked isolation: persist Parked, then
                // ACK; parking ACK is consumption disposal only,
                // never Delivered. Original member/reason kept.
                let proof=read_proof_file(&self.proof_file(&bid),&bid,
                    Some(&merged_fingerprint));
                let parked=State::Parked{
                    before:before.clone(),first_unknown_ms:started_ms,
                    reason:format!("batch_unknown:{reason}"),
                    ack_confirmed:false,
                    session:proof.as_ref().map(|p|p.session.clone()),
                    message_id:Some(bid.clone()),
                    fingerprint:Some(mfp.clone()),
                    stage:proof.as_ref().map(|p|p.stage.clone()),
                    attempts};
                let r=self.park_and_ack(msg,target,
                    &format!("{target}:{seq}"),seq,parked).await;
                if r!=DeliverResult::Done { return Some(r); }
            } else if !Self::ack(msg,target,&format!("{target}:{seq}")).await {
                return Some(DeliverResult::Waiting);
            }
            let next=cursor+1;
            if next>=members.len() {
                if !self.commit(&bid,None){
                    return Some(DeliverResult::Error("persist_batch_done".into()));
                }
                self.clear_blocked(target);
                eprintln!("deliver {target} batch {stage} complete members={}",members.len());
            } else if !self.commit(&bid,Some(State::Batch{
                created,cutoff,members,merged_fingerprint,before,
                stage,cursor:next,started_ms,reason,attempts})) {
                return Some(DeliverResult::Error("persist_batch_cursor".into()));
            }
            return Some(DeliverResult::Done);
        }
        // sending/unknown/failed_wait: fresh exact echo first.
        let proof=read_proof_file(&self.proof_file(&bid),&bid,
            Some(&merged_fingerprint));
        let snap=snapshot.lock().unwrap().clone();
        let now=now_ms();
        let echoed=snap.fresh(now,heartbeat_ms) && snap.turns.iter()
            .any(|t|t.role=="user"
                && body_fingerprint(&t.text)==merged_fingerprint);
        if echoed {
            if !self.commit(&bid,Some(State::Batch{created,cutoff,
                members,merged_fingerprint,before:vec![],
                stage:"acking".into(),cursor:0,started_ms,
                reason,attempts})) {
                return Some(DeliverResult::Error("persist_batch_delivered".into()));
            }
            self.note_delivered(target);
            eprintln!("deliver {target} batch outcome Delivered reconciled");
            return Some(DeliverResult::Waiting);
        }
        let head_ok=members.first().is_some_and(|(mseq,mfp)|
            seq==*mseq && body_fingerprint(body)==*mfp);
        if stage=="failed_wait" && !reason.is_empty() {
            if !head_ok {
                eprintln!("deliver {target} seq={seq} outcome Waiting reason=batch_failed_head_mismatch");
                return Some(DeliverResult::Waiting);
            }
            // Failed is proven-not-submitted and no fresh echo:
            // transfer attempts/reason to the head State::Failed
            // and dissolve. Members keep FIFO order, none ACKed;
            // existing=Failed blocks re-batching the same head.
            // Write head before deleting batch (crash-idempotent).
            let head_id=format!("{target}:{seq}");
            if !self.commit(&head_id,Some(State::Failed{
                attempts,reason:reason.clone(),draft_probes:0})) {
                return Some(DeliverResult::Error("persist_batch_failed_head".into()));
            }
            if !self.commit(&bid,None) {
                return Some(DeliverResult::Error("persist_batch_dissolve".into()));
            }
            self.clear_blocked(target);
            eprintln!("deliver {target} batch dissolved failed_wait reason={reason} attempts={attempts}");
            return Some(DeliverResult::Waiting);
        }
        if unknown_expired(started_ms,now) && head_ok {
            // Unknown/sending/legacy failed_wait (reason=""):
            // no fresh evidence at the existing limit. Draft
            // disposal first, only for a proof-bound readback
            // own draft: reconstruct the merged body from the
            // still-pending members (exact seq+fingerprint
            // match) and reuse clear_own_draft, which refuses
            // foreign/unknown drafts untouched and never
            // presses. No proof / write_pending /
            // maybe_submitted / foreign / unclear: no
            // destructive action. Clear failure never keeps
            // the batch at the head; the next ordinary message
            // stays behind the foreign-draft probe.
            if target=="gpt" {
                if let Some(p)=proof.as_ref().filter(|p|p.stage=="readback") {
                    if let Some((_,_,peeked))=ch.peek_backlog(target,seq).await {
                        let exact=peeked.len()>=members.len()
                            && peeked[..members.len()].iter()
                                .zip(members.iter()).all(|((s2,b2),(mseq,mfp))|
                                    s2==mseq && body_fingerprint(b2)==*mfp);
                        if exact {
                            let merged=merge_batch_body(target,
                                &peeked[..members.len()]);
                            if body_fingerprint(&merged)==merged_fingerprint {
                                let (g,b,bf,i,pr)=(gpt.clone(),merged,
                                    before.clone(),bid.clone(),p.clone());
                                let outcome=tokio::task::spawn_blocking(
                                    move || g.clear_own_draft(&b,&bf,&i,&pr))
                                    .await.unwrap_or(ClearOutcome::Retry);
                                eprintln!("deliver {target} batch draft_disposal outcome={outcome:?}");
                                if outcome==ClearOutcome::Delivered {
                                    if !self.commit(&bid,Some(State::Batch{
                                        created,cutoff,members,
                                        merged_fingerprint,before:vec![],
                                        stage:"acking".into(),cursor:0,
                                        started_ms,reason,attempts})) {
                                        return Some(DeliverResult::Error("persist_batch_delivered".into()));
                                    }
                                    self.note_delivered(target);
                                    return Some(DeliverResult::Waiting);
                                }
                            }
                        }
                    }
                }
            }
            if !self.commit(&bid,Some(State::Batch{created,cutoff,
                members,merged_fingerprint,before,
                stage:"parking".into(),cursor:0,started_ms,
                reason,attempts})) {
                return Some(DeliverResult::Error("persist_batch_parking".into()));
            }
            eprintln!("deliver {target} batch outcome Parking unknown_expired");
            return Some(DeliverResult::Waiting);
        }
        eprintln!("deliver {target} seq={seq} outcome Waiting reason=batch_unconfirmed stage={stage} proof={} age_ms={}",
            proof.as_ref().map(|p|p.stage.as_str()).unwrap_or("none"),
            now.saturating_sub(started_ms));
        Some(DeliverResult::Waiting)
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
            eprintln!("deliver {target} seq=none outcome Waiting reason=send_still_running");
            return DeliverResult::Waiting;
        }
        {
            let snap = snapshot.lock().expect("snapshot lock").clone();
            if self.nudge_intent_blocking(target, &snap, heartbeat_ms) {
                eprintln!("deliver {target} seq=none outcome Waiting reason=nudge_intent_blocking valid={} fresh={} stable_ms={}",
                    snap.valid, snap.fresh(now_ms(), heartbeat_ms), now_ms().saturating_sub(snap.last_changed_at_ms));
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
            Err(e) if e == FETCH_BUSY => {
                eprintln!("deliver {target} seq=none outcome Waiting reason=fetch_guard_busy");
                return DeliverResult::Waiting;
            }
            Err(e) => return DeliverResult::Error(e),
        };
        let (body, msg) = match ch.fetch_next_held(target, &consumer, &fetch_guard).await {
            Ok(Some(pair)) => pair,
            Ok(None) => return DeliverResult::Idle,
            // Issue42 clear holds the fetch gate: do not start a new
            // pull; started sends/ACKs/publishes are unaffected.
            Err(e) if e == FETCH_BUSY => {
                eprintln!("deliver {target} seq=none outcome Waiting reason=fetch_busy");
                return DeliverResult::Waiting;
            }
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
        if state.is_none() && info.delivered <= 1 { crate::telemetry::record("consumed", "channel", Some(target), Some(&id), None); }
        // Protected decision captured under the fetch gate; a clear
        // resolving this marker cannot interleave before this point.
        drop(fetch_guard);
        // 3.12B: an existing batch owns this direction's head.
        if let Some(r)=self.deliver_batch_head(ch,gpt,target,seq,&body,&msg,
            snapshot,heartbeat_ms).await { return r; }
        match state {
            Some(State::Delivered) => {
                // Terminal redelivery:补 ACK only, never resend.
                if Self::ack(&msg, target, &id).await {
                    self.commit(&id, None);
                    DeliverResult::Done
                } else {
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed state=delivered");
                    DeliverResult::Waiting
                }
            }
            Some(State::Parked {
                before,
                first_unknown_ms,
                reason,
                session,
                message_id,
                fingerprint,
                stage,
                attempts,
                ..
            }) => {
                if Self::ack(&msg, target, &id).await {
                    if self.commit(
                        &id,
                        Some(State::Parked {
                            before,
                            first_unknown_ms,
                            reason,
                            ack_confirmed: true,
                            session,
                            message_id,
                            fingerprint,
                            stage,
                            attempts,
                        }),
                    ) {
                        eprintln!("deliver {target} seq={seq} parked_ack ack=ok persist=ok");
                        DeliverResult::Done
                    } else {
                        eprintln!("deliver {target} seq={seq} outcome Error reason=persist_parked_ack ack=ok persist=failed");
                        DeliverResult::Error("persist_parked_ack".into())
                    }
                } else {
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed state=parked ack=failed");
                    DeliverResult::Waiting
                }
            }
            Some(State::Unknown {
                before,
                first_unknown_ms,
                reason: _,
                session,
                message_id,
                fingerprint,
                stage,
                attempts,
            })
            | Some(State::Attempting {
                before,
                started_ms: first_unknown_ms,
                session,
                message_id,
                fingerprint,
                stage,
                attempts,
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
                // 8137241898: bind proof session BEFORE fresh_echo.
                let file_proof = if target == "gpt" {
                    read_proof_file(
                        &proof_file_path(&self.state_file, &id),
                        &id, Some(&body_fingerprint(&body)))
                } else { None };
                // PR90 rework: strict ID/fingerprint/session
                // binding before reconcile; partial/conflicting
                // credential never confirms or ACKs.
                let binding = verify_reconcile_credential(
                    session.as_deref(), message_id.as_deref(),
                    fingerprint.as_deref(), stage.as_deref(),
                    file_proof.as_ref(), &id, &body);
                let credential_conflict = binding.is_err() || (target == "gpt"
                    && file_proof.is_none() && self.proof_file(&id).try_exists().unwrap_or(true));
                if credential_conflict {
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=credential_conflict reconcile=skipped");
                }
                let bound_session = binding.ok().flatten().filter(|_| !credential_conflict);
                let proof_bound = credential_conflict
                    || session.is_some() || message_id.is_some()
                    || fingerprint.is_some() || stage.is_some()
                    || file_proof.is_some();
                let maybe = stage.as_deref() == Some("maybe_submitted")
                    || file_proof.as_ref().is_some_and(
                        |p| p.stage == "maybe_submitted");
                let reconcile_started = std::time::Instant::now();
                let confirmed = if let (Some(session), "gpt") =
                    (&bound_session, target) {
                    // Busy read-only reconcile replaces this read
                    // for bound intents; unique-tail only if
                    // maybe_submitted. Never feeds ready/clear.
                    let g = gpt.clone();
                    let sc = tokio::task::spawn_blocking(
                        move || g.read_reconcile_snapshot())
                        .await.ok().and_then(|r| r.ok())
                        .map(|r| (Some(r.session), r.rows));
                    sc.as_ref().is_some_and(|sc| {
                        // Evidence only from the verified proof
                        // file; state alone carries none. Unique
                        // tail applies to readback proofs too:
                        // history_changed alone never vetoes it.
                        match &file_proof {
                            Some(p) => reconcile_confirm_proof(p, sc, &before, &body),
                            None => reconcile_confirm(session, sc, &before, &body),
                        }
                    })
                } else if proof_bound {
                    false
                } else {
                    let snap = snapshot.lock().unwrap();
                    snap.fresh(now, heartbeat_ms) && confirm_delivery(&before, &snap.turns, &body)
                };
                eprintln!("deliver {target} seq={seq} reconcile confirmed={confirmed} maybe={maybe} credential_conflict={credential_conflict} duration_ms={}",
                    reconcile_started.elapsed().as_millis());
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
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed_after_reconcile");
                        DeliverResult::Waiting
                    }
                } else if target == "gpt" && !credential_conflict
                    && matches!(self.state_of(&id),
                                Some(State::Unknown { .. }
                                     | State::Attempting { .. }))
                    && matches!(
                        Self::restore_proof_file(
                            &self.state_file, &id,
                            self.state_of(&id).unwrap()),
                        State::Recoverable { .. })
                {
                    // 0115 runtime proof recovery (no restart): a
                    // valid sender proof file converts live
                    // Unknown/Attempting to Recoverable, bound to
                    // this body; next patrol fresh-echo reconciles
                    // then resubmits through the fresh gate.
                    let restored = Self::restore_proof_file(
                        &self.state_file, &id,
                        self.state_of(&id).unwrap());
                    if let State::Recoverable { fingerprint, .. } = &restored {
                        if *fingerprint != body_fingerprint(&body) {
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=runtime_proof_fingerprint_mismatch");
                            return DeliverResult::Waiting;
                        }
                    }
                    if !self.commit(&id, Some(restored)) {
                        return DeliverResult::Error(
                            "persist_recoverable".into());
                    }
                    eprintln!("deliver {target} seq={seq} outcome Recoverable runtime_proof_file");
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=runtime_proof_restored_next_patrol");
                    DeliverResult::Waiting
                } else if unknown_expired(first_unknown_ms, now) {
                    // Isolate: persist Parked first, then release head.
                    let parked = State::Parked {
                        before,
                        first_unknown_ms,
                        reason: reason.clone(),
                        ack_confirmed: false,
                        session: session.clone(),
                        message_id: message_id.clone(),
                        fingerprint: fingerprint.clone(),
                        stage: stage.clone(),
                        attempts,
                    };
                    self.park_and_ack(&msg, target, &id, seq, parked).await
                } else {
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=unknown_unconfirmed state_reason={reason:?} age_ms={} proof_bound={proof_bound} session_bound={} attempts={attempts}",
                        now.saturating_sub(first_unknown_ms), bound_session.is_some());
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
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=clear_intent_pending");
                    DeliverResult::Waiting
                }
            }
            existing => {
                // Foreign-draft block unchanged: read-only probe
                // rounds, zero Sender entry; next patrol one
                // prewrite probe re-checks the editor. Head held,
                // subsequent queue never consumed.
                if target == "gpt" {
                    if let Some(State::Failed { attempts, reason, draft_probes: probes }) = &existing {
                        if reason == "foreign_draft_wait" && *probes < 1 {
                            if !self.commit(&id, Some(State::Failed {
                                attempts: *attempts,
                                reason: reason.clone(),
                                draft_probes: probes + 1,
                            })) { return DeliverResult::Error("persist_probe".into()); }
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=foreign_draft_probe probes={probes} prior_proof={:?}", prior_unclosed_proof(&self.state_file, target, seq));
                            return DeliverResult::Waiting;
                        }
                    }
                }
                // 3.12B: only a head actually blocked cross-patrol,
                // now fresh again, with >=2 same-direction pending,
                // forms a batch. Normal queueing never merges;
                // recovery/proof/foreign heads never batch.
                if target=="gpt" && self.blocked_due(target,seq)
                    && matches!(&existing,None)
                {
                    let snap=snapshot.lock().unwrap().clone();
                    if snap.fresh(now_ms(),heartbeat_ms) {
                        if let Some((created,cutoff,members))=
                            ch.peek_backlog(target,seq).await {
                            if members.len()>=2
                                && members[0].1==body {
                                let merged=merge_batch_body(target,&members);
                                if merged.len()>BATCH_MAX_BYTES {
                                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=batch_over_limit bytes={} members={}",merged.len(),members.len());
                                    return DeliverResult::Waiting;
                                }
                                let bid=batch_id(target);
                                let mf=body_fingerprint(&merged);
                                let mem:Vec<(u64,String)>=members.iter()
                                    .map(|(s2,b2)|(*s2,body_fingerprint(b2))).collect();
                                if self.send_still_running(target) { return DeliverResult::Waiting; }
                                let Some(send_guard) = crate::collaboration::enter() else { return DeliverResult::Waiting; };
                                let started=now_ms();
                                if !self.commit(&bid,Some(State::Batch{
                                    created:created.clone(),cutoff,
                                    members:mem.clone(),
                                    merged_fingerprint:mf.clone(),
                                    before:snap.turns.clone(),
                                    stage:"sending".into(),cursor:0,
                                    started_ms:started,
                                    reason:String::new(),attempts:0})) {
                                    return DeliverResult::Error("persist_batch".into());
                                }
                                eprintln!("deliver {target} batch submit members={} cutoff={cutoff} bytes={}",members.len(),merged.len());
                                let outcome=self.send_bounded(&bid,target,
                                    &merged,&snap.turns,gpt,muse,None,send_guard).await;
                                let (stage,reason,attempts)=match &outcome {
                                    Some(SendOutcome::Delivered(_))=>
                                        ("acking",String::new(),0),
                                    Some(SendOutcome::Failed(r))=>
                                        match classify_failed(r) {
                                        // Proven-not-submitted
                                        // Wait/Unavailable: dissolve,
                                        // members keep FIFO on the
                                        // ordinary path (foreign
                                        // draft enters its probe).
                                        FailedKind::Wait
                                        |FailedKind::Unavailable=>{
                                            if !self.commit(&bid,None) {
                                                return DeliverResult::Error("persist_batch_dissolve".into());
                                            }
                                            self.clear_blocked(target);
                                            eprintln!("deliver {target} batch dissolved reason={r}");
                                            return DeliverResult::Waiting;
                                        }
                                        FailedKind::Message=>
                                            ("failed_wait",r.clone(),1),
                                    },
                                    Some(SendOutcome::Unknown(r))=>
                                        ("unknown",r.clone(),0),
                                    Some(SendOutcome::Recoverable(p))=>
                                        ("unknown",p.reason.clone(),0),
                                    None=>("sending",String::new(),0),
                                };
                                if !self.commit(&bid,Some(State::Batch{
                                    created,cutoff,members:mem,
                                    merged_fingerprint:mf,
                                    before:snap.turns.clone(),
                                    stage:stage.into(),cursor:0,
                                    started_ms:started,reason,attempts})) {
                                    return DeliverResult::Error("persist_batch_stage".into());
                                }
                                if stage=="acking" { self.note_delivered(target); }
                                eprintln!("deliver {target} batch outcome stage={stage}");
                                return DeliverResult::Waiting;
                            }
                            self.clear_blocked(target);
                        }
                    }
                }
                // New send or explicit-failure retry.
                let attempts = match &existing {
                    Some(State::Failed { attempts, .. }) => *attempts,
                    _ => 0,
                };
                let recover_proof = match &existing {
                    Some(State::Recoverable { session, message_id, fingerprint, stage, reason, .. }) => {
                        // Evidence/conflict from the persisted
                        // proof file only; mismatch voids evidence
                        // and downgrades stage, never ACKs on it.
                        let file = if target == "gpt" {
                            read_proof_file(&self.proof_file(&id), &id,
                                Some(&body_fingerprint(&body)))
                        } else { None };
                        let base = RecoverProof { session: session.clone(), body: None,
                            message_id: message_id.clone(),
                            fingerprint: fingerprint.clone(), stage: stage.clone(),
                            reason: reason.clone(), pre_submit_users: vec![] };
                        let invalid = target == "gpt" && file.is_none()
                            && self.proof_file(&id).try_exists().unwrap_or(true);
                        merge_latest_stage(Some(base), file, target == "gpt")
                            .filter(|_| !invalid)
                    }
                    _ => None,
                };
                let recover_attempts = match &existing {
                    Some(State::Recoverable { attempts, .. }) => *attempts,
                    _ => 0,
                };
                let recover_started = match &existing {
                    Some(State::Recoverable { started_ms, .. }) => *started_ms,
                    _ => 0,
                };
                if let (None, Some(State::Recoverable { before, session,
                    message_id, fingerprint, .. })) = (&recover_proof, &existing) {
                    // Retain the original identity and deadline. Never let a
                    // conflicting file turn a recovery into a new send.
                    if !self.commit(&id, Some(State::Unknown {
                        before: before.clone(), first_unknown_ms: recover_started,
                        reason: "credential_conflict".into(), session: Some(session.clone()),
                        message_id: Some(message_id.clone()), fingerprint: Some(fingerprint.clone()),
                        stage: Some("maybe_submitted".into()), attempts: recover_attempts,
                    })) { return DeliverResult::Error("persist_unknown".into()); }
                    return DeliverResult::Waiting;
                }
                let before = if let (Some(proof), Some(State::Recoverable { before, .. })) =
                    (&recover_proof, &existing) {
                    if proof.message_id != id
                        || proof.fingerprint != body_fingerprint(&body) {
                        // Proof does not bind this message: reconcile only.
                        if !self.commit(&id, Some(State::Unknown {
                            before: before.clone(), first_unknown_ms: now_ms(),
                            reason: "recoverable_proof_mismatch".into(),
                            session: Some(proof.session.clone()),
                            message_id: Some(proof.message_id.clone()),
                            fingerprint: Some(proof.fingerprint.clone()),
                            stage: Some(proof.stage.clone()),
                            attempts: recover_attempts,
                        })) { return DeliverResult::Error("persist_unknown".into()); }
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=recoverable_proof_mismatch attempts={recover_attempts}");
                        return DeliverResult::Waiting;
                    }
                    // Cross-patrol: fresh_echo reconcile first, zero resend.
                    // ONE AX scan: session+history from same snapshot.
                    // Never patrol turns + separate identity read: a
                    // session switch between reads could false-ACK.
                    let scan = if target == "gpt"
                        && matches!(proof.stage.as_str(), "readback" | "write_pending" | "maybe_submitted") {
                        let g = gpt.clone();
                        tokio::task::spawn_blocking(move || g.read_snapshot())
                            .await.ok().and_then(|r| r.ok())
                    } else { None };
                    // Busy snapshots are only for confirmation, never for actions.
                    let confirmed = if scan.as_ref().is_some_and(|sc|
                        reconcile_confirm_proof(proof, sc, before, &body)) {
                        true
                    } else if target == "gpt" {
                        let g = gpt.clone();
                        let rsc = tokio::task::spawn_blocking(
                            move || g.read_reconcile_snapshot())
                            .await.ok().and_then(|r| r.ok())
                            .map(|r| (Some(r.session), r.rows));
                        rsc.as_ref().is_some_and(|sc|
                            reconcile_confirm_proof(proof, sc, before, &body))
                    } else { false };
                    eprintln!("deliver {target} seq={seq} reconcile stage={} confirmed={confirmed}", proof.stage);
                    if confirmed {
                        if !self.commit(&id, Some(State::Delivered)) {
                            return DeliverResult::Error("persist_delivered".into());
                        }
                        eprintln!("deliver {target} seq={seq} outcome Delivered recovery_reconciled");
                        if !is_shell_receipt(&body) { self.note_delivered(target); }
                        if Self::ack(&msg, target, &id).await {
                            self.commit(&id, None);
                            return DeliverResult::Done;
                        }
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed_after_recovery_reconcile");
                        return DeliverResult::Waiting;
                    }
                    // The AX scan awaits a worker. Sample freshness *after* it.
                    let snap = snapshot.lock().unwrap().clone();
                    let now = now_ms();
                    let continuous = recovery_scan_ok(scan.as_ref(), &proof.session, before, &body);
                    let ready = recovery_ready(&proof.stage, &snap, now, heartbeat_ms);
                    let uncertain = !matches!(proof.stage.as_str(), "readback" | "write_pending" | "maybe_submitted");
                    if uncertain && !unknown_expired(recover_started, now) {
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=maybe_submitted_reconcile_only");
                        return DeliverResult::Waiting;
                    }
                    let expired = recovery_evidence_expired(
                        recover_started, now, recover_attempts, continuous, ready);
                    let exhausted = recovery_exhausted(recover_attempts);
                    // A pending intent or possible press never authorizes cleanup.
                    if uncertain || (proof.stage == "write_pending" && (exhausted || expired)) {
                        let parked = State::Parked {
                            before: before.clone(),
                            first_unknown_ms: recover_started,
                            reason: match proof.stage.as_str() {
                                "write_pending" => "write_pending_unresolved",
                                _ => "maybe_submitted_unconfirmed",
                            }.into(),
                            ack_confirmed: false,
                            session: Some(proof.session.clone()),
                            message_id: Some(proof.message_id.clone()),
                            fingerprint: Some(proof.fingerprint.clone()),
                            stage: Some(proof.stage.clone()),
                            attempts: recover_attempts,
                        };
                        return self.park_and_ack(&msg, target, &id, seq, parked).await;
                    }
                    // Never bypass proof-bound disposal on the deadline path.
                    // The worker does a new force-restore scan and independently
                    // verifies session, exact draft, history and echo before clear.
                    // Preserve the existing wait for transient history drift.
                    if exhausted || expired {
                        let final_check = expired || recover_attempts >= RECOVERY_LIMIT + 3;
                        if target == "gpt" && !continuous && !final_check {
                            if scan.is_some() {
                                if !self.commit(&id, Some(State::Recoverable {
                                    before: before.clone(),
                                    started_ms: recover_started,
                                    session: proof.session.clone(),
                                    message_id: proof.message_id.clone(),
                                    fingerprint: proof.fingerprint.clone(),
                                    stage: proof.stage.clone(),
                                    reason: "history_unresolved_clear_wait".into(),
                                    attempts: recover_attempts + 1,
                                })) { return DeliverResult::Error("persist_recoverable".into()); }
                            }
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=history_unresolved_zero_clear attempts={recover_attempts}");
                            return DeliverResult::Waiting;
                        }
                        let outcome = if target == "gpt" {
                            // Never race an in-flight worker or erase after an
                            // observed session/history conflict. A missing scan
                            // can be retried by the guarded clear worker itself.
                            if self.send_still_running(target) { return DeliverResult::Waiting; }
                            if !continuous && scan.is_some() {
                                ClearOutcome::Retry
                            } else {
                                let (g, b, bf, i, p) = (gpt.clone(),
                                    body.clone(), before.clone(), id.clone(), proof.clone());
                                tokio::task::spawn_blocking(move ||
                                    g.clear_own_draft(&b, &bf, &i, &p))
                                    .await.unwrap_or(ClearOutcome::Retry)
                            }
                        } else { ClearOutcome::Cleared };
                        match outcome {
                            ClearOutcome::Retry if final_check => {
                                // Clear unresolved: isolate per
                                // original deadline, retain proof,
                                // never repeat clear forever. Next
                                // head waits on foreign-draft probe.
                                let parked = State::Parked {
                                    before: before.clone(),
                                    first_unknown_ms: recover_started,
                                    reason: "clear_unresolved".into(),
                                    ack_confirmed: false,
                                    session: Some(proof.session.clone()),
                                    message_id: Some(proof.message_id.clone()),
                                    fingerprint: Some(proof.fingerprint.clone()),
                                    stage: Some(proof.stage.clone()),
                                    attempts: recover_attempts,
                                };
                                return self.park_and_ack(&msg, target, &id, seq, parked).await;
                            }
                            ClearOutcome::Retry => {
                                if !self.commit(&id, Some(
                                    State::Recoverable {
                                        before: before.clone(),
                                        started_ms: recover_started,
                                        session: proof.session.clone(),
                                        message_id: proof.message_id.clone(),
                                        fingerprint: proof.fingerprint.clone(),
                                        stage: proof.stage.clone(),
                                        reason:
                                            "recovery_exhausted_clear_retry"
                                                .into(),
                                        attempts: recover_attempts + 1,
                                    })) {
                                    return DeliverResult::Error(
                                        "persist_recoverable".into());
                                }
                                eprintln!("deliver {target} seq={seq} outcome Waiting clear_retry");
                                eprintln!("deliver {target} seq={seq} outcome Waiting reason=clear_retry");
                                return DeliverResult::Waiting;
                            }
                            ClearOutcome::Delivered => {
                                if !self.commit(&id, Some(State::Delivered)) {
                                    return DeliverResult::Error(
                                        "persist_delivered".into());
                                }
                                if !is_shell_receipt(&body) {
                                    self.note_delivered(target);
                                }
                                if Self::ack(&msg, target, &id).await {
                                    self.commit(&id, None);
                                    return DeliverResult::Done;
                                }
                                eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed_after_clear_delivered");
                                return DeliverResult::Waiting;
                            }
                            ClearOutcome::Cleared => {}
                        }
                        let parked = State::Parked {
                            before: before.clone(),
                            first_unknown_ms: recover_started,
                            reason: (if expired { "recovery_expired_draft_cleared" }
                                else { "recovery_attempts_exhausted_draft_cleared" }).into(),
                            ack_confirmed: false,
                            session: Some(proof.session.clone()),
                            message_id: Some(proof.message_id.clone()),
                            fingerprint: Some(proof.fingerprint.clone()),
                            stage: Some(proof.stage.clone()),
                            attempts: recover_attempts,
                        };
                        return self.park_and_ack(&msg, target, &id, seq, parked).await;
                    }
                    if !continuous {
                        if scan.is_some() && !self.commit(&id, Some(State::Recoverable {
                            before: before.clone(), started_ms: recover_started,
                            session: proof.session.clone(), message_id: proof.message_id.clone(),
                            fingerprint: proof.fingerprint.clone(), stage: proof.stage.clone(),
                            reason: "fresh_evidence_unresolved".into(), attempts: recover_attempts + 1,
                        })) {
                            return DeliverResult::Error("persist_recoverable".into());
                        }
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=recovery_fresh_evidence scan_present={} scan_session_match={} attempts={recover_attempts}",
                            scan.is_some(), scan.as_ref().and_then(|(s, _)| s.as_deref()) == Some(proof.session.as_str()));
                        return DeliverResult::Waiting;
                    }
                    // Only proceed after session, history and stage-specific freshness checks.
                    if !ready {
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=recovery_not_ready valid={} fresh={} stable_ms={}",
                            snap.valid, snap.fresh(now, heartbeat_ms), now.saturating_sub(snap.last_changed_at_ms));
                        return DeliverResult::Waiting;
                    }
                    before.clone()
                } else {
                    let snap = snapshot.lock().unwrap().clone();
                    let now = now_ms();
                    if !snap.fresh(now, heartbeat_ms) {
                        self.note_blocked(target,seq);
                        // 0115 gate exception (see const): one
                        // rate-limited Sender entry; Sender
                        // force-restores, rescans, and refuses
                        // busy/foreign/session mismatch itself.
                        let last=*self.gate_exception_last.lock()
                            .unwrap().get(target).unwrap_or(&0);
                        if gate_exception_due(target,false,
                            snap.turns.len(),snap.observed_at_ms,
                            last,now) {
                            self.gate_exception_last.lock().unwrap()
                                .insert(target.to_string(),now);
                            eprintln!("deliver {target} seq={seq} gate_exception sender_entry invalid_age_ms={} turns={}",
                                now.saturating_sub(snap.observed_at_ms),
                                snap.turns.len());
                            snap.turns.clone()
                        } else {
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=fresh_gate valid={} fresh={} stable_ms={} turns={}",
                                snap.valid, snap.fresh(now, heartbeat_ms), now.saturating_sub(snap.last_changed_at_ms), snap.turns.len());
                            return DeliverResult::Waiting;
                        }
                    } else { snap.turns.clone() }
                };
                let started_ms = now_ms();
                let attempt_session = recover_proof.as_ref().map(|p| p.session.clone());
                let is_recovery = recover_proof.is_some();
                let attempt_no = if is_recovery { recover_attempts + 1 } else { 0 };
                let prior_fingerprint = recover_proof.as_ref()
                    .map(|p| p.fingerprint.clone());
                let attempt_stage = recover_proof.as_ref()
                    .map(|p| p.stage.clone());
                // Persist Attempting BEFORE any press. Recovery
                // attempts retain proof+attempt_no (restart decode
                // -> Recoverable, fresh-scan gated). Normal sends
                // persist NO proof: ownership proof is written by
                // the sender to the proof file only after AXValue
                // write. Any possible press must first persist maybe_submitted.
                if self.send_still_running(target) { return DeliverResult::Waiting; }
                let Some(send_guard) = crate::collaboration::enter() else { return DeliverResult::Waiting; };
                if !self.commit(
                    &id,
                    Some(State::Attempting {
                        before: before.clone(),
                        started_ms,
                        session: attempt_session.clone(),
                        message_id: if is_recovery {
                            Some(id.clone())
                        } else { None },
                        fingerprint: prior_fingerprint.clone(),
                        stage: attempt_stage.clone(),
                        attempts: attempt_no,
                    }),
                ) {
                    // Intent not persisted: zero send.
                    return DeliverResult::Error("persist_attempting".into());
                }
                let Some(outcome) = self.send_bounded(&id, target, &body, &before, gpt, muse, recover_proof, send_guard).await
                else {
                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=send_bounded_none is_recovery={is_recovery} attempt_no={attempt_no}");
                    return DeliverResult::Waiting;
                };
                // Effective stage after this attempt: latest
                // proof file wins; recovery with missing file and
                // a Failed (prewrite) outcome keeps readback only
                // if sender never pressed -- Failed codes are
                // prewrite, but a maybe_submitted file proves a
                // press in this intent, so it must win.
                let attempt_stage = if is_recovery && target == "gpt" {
                    match read_proof_file(&self.proof_file(&id), &id,
                        Some(&body_fingerprint(&body))) {
                        Some(p) if p.stage == "maybe_submitted" =>
                            Some("maybe_submitted".into()),
                        _ => attempt_stage.clone(),
                    }
                } else { attempt_stage.clone() };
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
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=ack_failed_after_send_delivered");
                            DeliverResult::Waiting
                        }
                    }
                    SendOutcome::Unknown(reason) => {
                        eprintln!("deliver {target} seq={seq} outcome Unknown {reason}");
                        // 0115: valid sender proof file bound to
                        // this body/session converts Unknown to
                        // Recoverable immediately (runtime, no
                        // restart, no Parked draft deadlock).
                        let file_proof = if target == "gpt"
                            && !id.starts_with("nudge:") {
                            read_proof_file(&self.proof_file(&id), &id,
                                Some(&body_fingerprint(&body)))
                                .filter(|p| attempt_session.as_deref()
                                    .map_or(true, |s| s == p.session))
                        } else { None };
                        if let Some(p) = file_proof {
                            if !self.commit(&id, Some(State::Recoverable {
                                before,
                                started_ms: if is_recovery {
                                    recover_started
                                } else { started_ms },
                                session: p.session,
                                message_id: p.message_id,
                                fingerprint: p.fingerprint,
                                stage: p.stage,
                                reason,
                                attempts: attempt_no,
                            })) {
                                return DeliverResult::Error(
                                    "persist_recoverable".into());
                            }
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=unknown_proof_recoverable");
                            return DeliverResult::Waiting;
                        }
                        if !self.commit(
                            &id,
                            Some(State::Unknown {
                                before,
                                first_unknown_ms: now_ms(),
                                reason,
                                session: attempt_session,
                                message_id: if is_recovery {
                                    Some(id.clone())
                                } else { None },
                                fingerprint: prior_fingerprint,
                                // Recovery attempt with no matching
                                // latest proof file may have pressed:
                                // reconcile-only, never readback.
                                stage: if is_recovery {
                                    Some("maybe_submitted".into())
                                } else { attempt_stage.clone() },
                                attempts: attempt_no,
                            }),
                        ) {
                            // Attempting remains; reconcile, never resend.
                            return DeliverResult::Error("persist_unknown".into());
                        }
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=unknown_no_proof");
                        DeliverResult::Waiting
                    }
                    SendOutcome::Recoverable(proof) => {
                        eprintln!("deliver {target} seq={seq} outcome Recoverable {}", proof.reason);
                        // Latest proof-file stage wins over the
                        // outcome credential (pressed -> maybe).
                        let proof = if target == "gpt"
                            && !id.starts_with("nudge:") {
                            merge_latest_stage(Some(proof.clone()),
                                read_proof_file(&self.proof_file(&id), &id,
                                    Some(&body_fingerprint(&body))),
                                is_recovery).unwrap_or_else(|| RecoverProof {
                                    stage: "maybe_submitted".into(), ..proof
                                })
                        } else { proof };
                        if proof.message_id != id
                            || proof.fingerprint != body_fingerprint(&body)
                            || proof.session.is_empty() {
                            if !self.commit(&id, Some(State::Unknown {
                                before, first_unknown_ms: now_ms(),
                                reason: "recoverable_proof_mismatch".into(),
                                session: Some(proof.session.clone()),
                                message_id: Some(proof.message_id.clone()),
                                fingerprint: Some(proof.fingerprint.clone()),
                                stage: Some(proof.stage.clone()),
                                attempts: attempt_no,
                            })) { return DeliverResult::Error("persist_unknown".into()); }
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=recoverable_outcome_proof_mismatch");
                            return DeliverResult::Waiting;
                        }
                        if !self.commit(&id, Some(State::Recoverable {
                            before,
                            started_ms: if is_recovery {
                                recover_started
                            } else { started_ms },
                            session: proof.session,
                            message_id: proof.message_id,
                            fingerprint: proof.fingerprint,
                            stage: proof.stage.clone(),
                            reason: proof.reason,
                            attempts: attempt_no,
                        })) { return DeliverResult::Error("persist_recoverable".into()); }
                        eprintln!("deliver {target} seq={seq} outcome Waiting reason=recoverable_next_patrol");
                        DeliverResult::Waiting
                    }
                    SendOutcome::Failed(reason) => {
                        eprintln!("deliver {target} seq={seq} outcome Failed {reason}");
                        if is_recovery {
                            // Each recovery attempt increments, even
                            // Wait/Unavailable (draft_blocked): no
                            // infinite loop. At bound: Parked
                            // retaining proof, ack/release head.
                            if recovery_exhausted(attempt_no) {
                                // 0115: do not Park with the own
                                // draft still blocking the queue.
                                // Restore Recoverable at the bound;
                                // next patrol reconciles fresh_echo,
                                // then safe-disposes the draft and
                                // Parks, releasing the next message.
                                if !self.commit(&id, Some(
                                    State::Recoverable {
                                        before,
                                        started_ms: recover_started,
                                        session: attempt_session.clone()
                                            .unwrap_or_default(),
                                        message_id: id.clone(),
                                        fingerprint: prior_fingerprint
                                            .clone().unwrap_or_default(),
                                        stage: attempt_stage.clone().unwrap_or_else(|| "readback".into()),
                                        reason: format!(
                                            "recovery_exhausted:{reason}"),
                                        attempts: attempt_no,
                                    })) {
                                    return DeliverResult::Error(
                                        "persist_recoverable".into());
                                }
                                eprintln!("deliver {target} seq={seq} outcome Waiting reason=recovery_exhausted_clear_next attempt_no={attempt_no}");
                                return DeliverResult::Waiting;
                            }
                            if !self.commit(&id, Some(State::Recoverable {
                                before,
                                started_ms: recover_started,
                                session: attempt_session.clone()
                                    .unwrap_or_default(),
                                message_id: id.clone(),
                                fingerprint: prior_fingerprint.clone()
                                    .unwrap_or_default(),
                                stage: attempt_stage.clone().unwrap_or_else(|| "readback".into()),
                                reason: format!("recovery_failed:{reason}"),
                                attempts: attempt_no,
                            })) {
                                return DeliverResult::Error(
                                    "persist_recoverable".into());
                            }
                            eprintln!("deliver {target} seq={seq} outcome Waiting reason=recovery_failed_next attempt_no={attempt_no}");
                            return DeliverResult::Waiting;
                        }
                        match classify_failed(&reason) {
                            FailedKind::Wait => {
                                // Foreign/unknown draft: enter
                                // read-only probe rounds instead of
                                // re-entering Sender every patrol.
                                if target == "gpt" {
                                    if let Some(fp) = reason.strip_prefix("prewrite_code=34:foreign_draft:") {
                                        if let Some(pr) = match_own_draft(&self.state_file, target, seq, fp).filter(|p| matches!(self.states.lock().unwrap().get(&p.message_id), Some(State::Parked{..}|State::Unknown{..}|State::Recoverable{..}))) {
                                            if let Some(b) = pr.body.clone() {
                                                let bf: Vec<Turn> = pr.pre_submit_users.iter().map(|u| Turn { role: "user".into(), text: u.clone() }).collect();
                                                let (g, i, pr2) = (gpt.clone(), pr.message_id.clone(), pr.clone());
                                                let outcome = if pr.stage == "maybe_submitted" && !claim_recovery_press(&self.state_file, &pr.message_id) { ClearOutcome::Retry } else { tokio::task::spawn_blocking(move || { let scan = g.read_snapshot().unwrap_or_default(); if reconcile_confirm_proof(&pr2, &scan, &bf, &b) { return ClearOutcome::Delivered; } if matches!(pr2.stage.as_str(), "readback" | "write_pending" | "maybe_submitted") { match g.send_recover_proof(&b,&bf,&i,Some(&pr2),None){SendOutcome::Delivered(_)=>ClearOutcome::Delivered,_=>ClearOutcome::Retry} } else { ClearOutcome::Retry } }).await.unwrap_or(ClearOutcome::Retry) };
                                                eprintln!("deliver {target} seq={seq} own_draft_recovery outcome={outcome:?} prior={}", pr.message_id);
                                                if outcome == ClearOutcome::Delivered { if !self.commit(&pr.message_id, Some(State::Delivered)) { eprintln!("own_draft persist_delivered_failed id={}", pr.message_id); return DeliverResult::Error("persist_own_draft_delivered".into()); } } else if outcome == ClearOutcome::Cleared {
                                                    if !self.commit(&pr.message_id, Some(State::Recoverable { before: pr.pre_submit_users.iter().map(|u| Turn { role: "user".into(), text: u.clone() }).collect(), started_ms: now_ms(), session: pr.session.clone(), message_id: pr.message_id.clone(), fingerprint: pr.fingerprint.clone(), stage: pr.stage.clone(), reason: "own_draft_cleared_reconcile_pending".into(), attempts: 0 })) { eprintln!("own_draft persist_failed id={}", pr.message_id); return DeliverResult::Error("persist_own_draft_recovery".into()); }
                                                }
                                            }
                                        }
                                    }
                                }
                                let next = if reason.starts_with("prewrite_code=34:foreign_draft")
                                    || reason == "prewrite_code=34:unknown"
                                    || reason == "prewrite_code=34" {
                                    Some(State::Failed { attempts,
                                        reason: "foreign_draft_wait".into(),
                                        draft_probes: preserved_draft_probes(&existing) })
                                } else { existing };
                                if !self.commit(&id, next) {
                                    return DeliverResult::Error("persist_revoke".into());
                                }
                                eprintln!("deliver {target} seq={seq} outcome Waiting reason=failed_wait_revoked");
                                DeliverResult::Waiting
                            }
                            FailedKind::Unavailable => {
                                eprintln!(
                                    "deliver target unavailable target={target} reason={reason}"
                                );
                                if !self.commit(&id, existing) {
                                    return DeliverResult::Error("persist_revoke".into());
                                }
                                eprintln!("deliver {target} seq={seq} outcome Waiting reason=failed_unavailable_revoked");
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
                                        message_id: None,
                                        fingerprint: None,
                                        stage: None,
                                        attempts: 0,
                                    };
                                    self.park_and_ack(&msg, target, &id, seq, parked).await
                                } else if !self
                                    .commit(&id, Some(State::Failed { attempts, reason, draft_probes: 0 }))
                                {
                                    return DeliverResult::Error("persist_failed".into());
                                } else {
                                    eprintln!("deliver {target} seq={seq} outcome Waiting reason=failed_retry attempts={attempts}");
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
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")),
            stage: Some("readback".into()),
            attempts: 2,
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
                    message_id: None,
                    fingerprint: None,
                    stage: None,
                    attempts: 0,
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
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")),
            stage: Some("readback".into()),
            attempts: 3,
        };
        assert_eq!(decode(&encode(&parked), 9).unwrap(), parked);
        let _ = std::fs::remove_file(&file);
    }
    #[test]
    fn boundary_classification() {
        // Group 4: wait/unavailable/message failure are distinct.
        assert_eq!(classify_failed("prewrite_code=12"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=34"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=34:foreign_draft"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=34:unknown"), FailedKind::Wait);
        assert_eq!(classify_failed("prewrite_code=34:proof_mismatch"), FailedKind::Message);
        // Bare/unproven 35 never Wait; verified submit_not_taken does.
        assert_ne!(classify_failed("prewrite_code=35"), FailedKind::Wait);
        assert_eq!(classify_failed("submit_not_taken"), FailedKind::Wait);
        // Invalid or stale samples never permit action, regardless of proof.
        let mut snap = Snapshot::default();
        let anchor = Turn { role: "user".into(), text: "anchor".into() };
        for stage in ["readback", "write_pending"] {
            assert!(!recovery_ready(stage, &snap, 0, 5_000));
        }
        // Same user history, assistant text changes on every patrol.
        for tick in 0..=6 {
            let at = 1_000 + tick * 5_000;
            snap.observe(vec![anchor.clone(), Turn {
                role: "assistant".into(), text: tick.to_string(),
            }], at);
            assert!(recovery_ready("write_pending", &snap, at + 4, 5_000));
            // No stable wait: readback ready on valid+fresh
            // even while assistant text changes every patrol.
            assert!(recovery_ready("readback", &snap, at + 4, 5_000));
        }
        let at = snap.observed_at_ms;
        assert!(recovery_ready("readback", &snap, at + 5_000, 5_000));
        for stage in ["unknown", ""] {
            assert!(!recovery_ready(stage, &snap, at + 5_000, 5_000));
        }
        for stage in ["readback", "write_pending"] {
            assert!(!recovery_ready(stage, &snap, at + 5_001, 5_000));
        }
        snap.invalidate();
        assert!(!recovery_ready("write_pending", &snap, at + 1, 5_000));
        // Persisted proof round-trips; missing proof -> Unknown.
        let st = State::Recoverable {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: "s".into(), message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), stage: "readback".into(), reason: "prepress_timeout".into(),
            attempts: 1,
        };
        assert_eq!(decode(&encode(&st), 9), Some(st));
        let broken = encode(&State::Recoverable {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: String::new(), message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), stage: "readback".into(), reason: "prepress_timeout".into(),
            attempts: 0,
        });
        assert!(matches!(decode(&broken, 9), Some(State::Unknown { .. })));
        // Restart Attempting WITHOUT complete proof (normal send:
        // proof lives in the sender proof file, not pre-persisted):
        // Unknown reconcile-only, partial fields retained.
        let crash = encode(&State::Attempting {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: Some("s".into()),
            message_id: None, fingerprint: None, stage: None, attempts: 0,
        });
        assert_eq!(decode(&crash, 9), Some(State::Unknown {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            first_unknown_ms: 7, reason: "restart_attempting".into(),
            session: Some("s".into()),
            message_id: None, fingerprint: None, stage: None, attempts: 0,
        }));
        // Restart Attempting WITH complete proof (recovery attempt):
        // Unknown until latest proof-file stage merged (crash may
        // be after maybe_submitted+press, never downgrade).
        let crash_proof = encode(&State::Attempting {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            started_ms: 7, session: Some("s".into()),
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")), stage: Some("readback".into()), attempts: 2,
        });
        assert_eq!(decode(&crash_proof, 9), Some(State::Unknown {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            first_unknown_ms: 7, reason: "restart_attempting".into(),
            session: Some("s".into()),
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")),
            stage: Some("readback".into()), attempts: 2,
        }));
        // Anchorless history never continuous; same-session B rejects.
        let assistant_only = vec![Turn { role: "assistant".into(), text: "r".into() }];
        let scan_a = (Some("s".to_string()), assistant_only.clone());
        assert!(!recovery_scan_ok(Some(&scan_a), "s", &assistant_only, "msg"));
        assert!(!recovery_scan_ok(Some(&scan_a), "s", &[], "msg"));
        // Proof+attempts retained through Unknown encode/decode.
        let unk = State::Unknown {
            before: vec![Turn { role: "user".into(), text: "hi".into() }],
            first_unknown_ms: 7, reason: "echo_missing".into(),
            session: Some("s".into()),
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")), stage: Some("readback".into()), attempts: 2,
        };
        assert_eq!(decode(&encode(&unk), 9), Some(unk));
        // Legacy recoverable without stage: reconcile-only Unknown.
        let legacy = r#"{"v":2,"state":"recoverable","before":[],"attempt_started_at_ms":7,"session":"s","message_id":"gpt:7","fingerprint":"x","reason":"r","attempts":1}"#;
        assert!(matches!(decode(legacy, 9), Some(State::Unknown { .. })));
        // Attempts bound + fresh-scan evidence + proof path.
        let end = 1 + UNKNOWN_LIMIT_MS;
        assert!(!recovery_evidence_expired(1, end - 1, 0, false, false));
        assert!(recovery_evidence_expired(1, end, 0, false, false));
        assert!(recovery_evidence_expired(1, end, 1, true, false));
        assert!(!recovery_evidence_expired(1, end, RECOVERY_LIMIT, true, false));
        assert!(!recovery_exhausted(2));
        assert!(recovery_exhausted(3));
        let before = vec![Turn { role: "user".into(), text: "hi".into() }];
        let scan = (Some("s".to_string()), before.clone());
        assert!(recovery_scan_ok(Some(&scan), "s", &before, "msg"));
        assert!(!recovery_scan_ok(None, "s", &before, "msg"));
        let other = (Some("x".to_string()), before.clone());
        assert!(!recovery_scan_ok(Some(&other), "s", &before, "msg"));
        // Ends with before, but echo count increased: reject.
        let echoed = (Some("s".to_string()),
            vec![Turn { role: "user".into(), text: "msg".into() },
                 Turn { role: "user".into(), text: "hi".into() }]);
        assert!(!recovery_scan_ok(Some(&echoed), "s", &before, "msg"));
        // New user input B after before=[A]: no press/clear.
        let drifted = (Some("s".to_string()),
            vec![Turn { role: "user".into(), text: "hi".into() },
                 Turn { role: "user".into(), text: "later".into() }]);
        assert!(!recovery_scan_ok(Some(&drifted), "s", &before, "msg"));
        // No overlap: reject. Unique sliding suffix: accept.
        let slid = (Some("s".to_string()),
            vec![Turn { role: "assistant".into(), text: "reply".into() }]);
        assert!(!recovery_scan_ok(Some(&slid), "s", &before, "msg"));
        assert_eq!(proof_file_path(Path::new("/tmp/state.txt"), "gpt:7"),
                   PathBuf::from("/tmp/state.txt.proof-gpt-7.json"));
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
                message_id: None,
                fingerprint: None,
                stage: None,
                attempts: 0,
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
                message_id: None,
                fingerprint: None,
                stage: None,
                attempts: 0,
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
    #[tokio::test]
    async fn nudge_delayed_eligibility_uses_fresh_snapshot() {
        // Snapshot valid/idle when the (simulated bounded)
        // eligibility query starts, invalidated during the
        // wait. maybe_nudge clones the snapshot only after
        // that await, so the gate must close: zero sends.
        let start = now_ms();
        let snapshot = Arc::new(Mutex::new(Snapshot {
            turns: vec![],
            observed_at_ms: start,
            last_changed_at_ms: start - 60_000,
            valid: true,
            ..Default::default()
        }));
        let during = snapshot.clone();
        let invalidator = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            during.lock().unwrap().invalidate();
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        invalidator.await.unwrap();
        let eligibility = "task";
        let snap = snapshot.lock().unwrap().clone();
        let now = now_ms();
        let mut sends = 0;
        if eligibility != "none"
            && Runtime::nudge_gate_allows("gpt", &snap, now, 5_000, false, false, 0)
        {
            sends += 1;
        }
        assert_eq!(sends, 0);
        // Stale (not fresh) snapshot after the wait: zero sends.
        let stale = Snapshot {
            turns: vec![],
            observed_at_ms: now - 10_000,
            last_changed_at_ms: now - 60_000,
            valid: true,
            ..Default::default()
        };
        assert!(!Runtime::nudge_gate_allows(
            "gpt", &stale, now, 5_000, false, false, 0
        ));
        // Positive control: fresh, valid, idle 30s allows.
        let fresh = Snapshot {
            turns: vec![],
            observed_at_ms: now,
            last_changed_at_ms: now - 60_000,
            valid: true,
            ..Default::default()
        };
        assert!(Runtime::nudge_gate_allows(
            "gpt", &fresh, now, 5_000, false, false, 0
        ));
        // Original gates unchanged: Muse not Idle, pending,
        // unknown, and <30s since last nudge all stay closed.
        assert!(!Runtime::nudge_gate_allows(
            "muse", &fresh, now, 5_000, false, false, 0
        ));
        assert!(!Runtime::nudge_gate_allows(
            "gpt", &fresh, now, 5_000, true, false, 0
        ));
        assert!(!Runtime::nudge_gate_allows(
            "gpt", &fresh, now, 5_000, false, true, 0
        ));
        assert!(!Runtime::nudge_gate_allows(
            "gpt", &fresh, now, 5_000, false, false, now - 1_000
        ));
    }
    #[test]
    fn slow_query_continuous_idle_nudge_gate() {
        // Regression (PR93 isolation): history 2.6s + watch
        // 3.1s exceeds the 5s heartbeat, so the next patrol
        // cycle starts (mark_state_pending) before the woken
        // deliver task finishes its eligibility/consumer
        // awaits and reads the snapshot. The just-landed Idle
        // sample must survive that pending mark while fresh,
        // or >35s continuous idle yields zero nudge attempts.
        let now = 1_000_000u64;
        let mut snap = Snapshot {
            turns: vec![],
            observed_at_ms: now - 3_100,
            last_changed_at_ms: now - 40_000,
            valid: true,
            agent_state: crate::gpt_adapter::AdapterState::Idle,
            state_observed_at_ms: now - 100,
            idle_since_ms: now - 40_000,
        };
        snap.mark_state_pending();
        assert!(Runtime::nudge_gate_allows(
            "muse", &snap, now, 5_000, false, false, 0
        ));
        // Real Busy / Unknown samples still block, pending
        // mark or not.
        for state in [
            crate::gpt_adapter::AdapterState::Busy,
            crate::gpt_adapter::AdapterState::Unknown,
        ] {
            let mut blocked = snap.clone();
            blocked.agent_state = state;
            blocked.mark_state_pending();
            assert!(!Runtime::nudge_gate_allows(
                "muse", &blocked, now, 5_000, false, false, 0
            ));
        }
        // A sample older than one heartbeat is stale and
        // blocks: pending never extends usable age.
        let mut stale = snap.clone();
        stale.state_observed_at_ms = now - 5_001;
        stale.mark_state_pending();
        assert!(!Runtime::nudge_gate_allows(
            "muse", &stale, now, 5_000, false, false, 0
        ));
    }
    #[test]
    fn task_nudge_eligibility_rules() {
        use crate::factory::{task_nudge_assignee, Task, TaskStatus};
        let mk = |status: TaskStatus, assignee: Option<&str>, blocker: Option<&str>| Task {
            id: "BRIDGE-2-0117".into(), project_id: "bridge-2".into(),
            title: "t".into(), description: String::new(), priority: 1,
            status, assignee: assignee.map(Into::into), branch: None,
            pr_number: None, blocker: blocker.map(Into::into),
            milestone_id: None, resolution_note: None,
            created_at: String::new(), updated_at: String::new(),
            completed_at: None, revision: 1,
        };
        let one = vec![mk(TaskStatus::InProgress, Some("Muse"), None)];
        assert_eq!(task_nudge_assignee(&one, 1).as_deref(), Some("muse"));
        assert_eq!(task_nudge_assignee(&[mk(TaskStatus::Completed, Some("muse"), None)], 1), None);
        assert_eq!(task_nudge_assignee(&[mk(TaskStatus::InProgress, Some("muse"), Some("wait ruling"))], 1), None);
        assert_eq!(task_nudge_assignee(&[], 0), None);
        assert_eq!(task_nudge_assignee(&one, 2), None);
        assert_eq!(task_nudge_assignee(&[mk(TaskStatus::InProgress, Some("murphy"), None)], 1), None);
        assert_eq!(task_nudge_assignee(&[mk(TaskStatus::InProgress, None, None)], 1), None);
        let g = vec![mk(TaskStatus::InProgress, Some("GPT"), Some("  "))];
        assert_eq!(task_nudge_assignee(&g, 1).as_deref(), Some("gpt"));
    }
    #[test]
    fn nudge_unknown_expiry() {
        let rt = Runtime::load(tmp_state("nudge-unknown-expiry"));
        let now = now_ms();
        // Expired residual Unknown (cleared seq, never head again)
        // must not block nudge forever.
        assert!(rt.commit("gpt:1", Some(State::Unknown {
            before: vec![], first_unknown_ms: now - 31_000,
            reason: "x".into(), session: None, message_id: None,
            fingerprint: None, stage: None, attempts: 0 })));
        assert!(!rt.nudge_unknown_blocking("gpt", now));
        // Fresh Unknown still blocks; other target unaffected.
        assert!(rt.commit("muse:1", Some(State::Unknown {
            before: vec![], first_unknown_ms: now,
            reason: "x".into(), session: None, message_id: None,
            fingerprint: None, stage: None, attempts: 0 })));
        assert!(rt.nudge_unknown_blocking("muse", now));
        assert!(!rt.nudge_unknown_blocking("gpt", now));
        // Expired Attempting likewise; Parked never blocks.
        assert!(rt.commit("gpt:2", Some(State::Attempting {
            before: vec![], started_ms: now - 31_000,
            session: None, message_id: None, fingerprint: None,
            stage: None,
            attempts: 0 })));
        assert!(!rt.nudge_unknown_blocking("gpt", now));
    }
    #[test]
    fn recovery_press_crash_restart_never_downgrades() {
        // Attempting(write_pending) persisted, sender wrote
        // maybe_submitted + pressed, crash before echo: restart
        // must yield maybe_submitted reconcile-only, zero press.
        let file = tmp_state("press-crash");
        let _ = std::fs::remove_file(&file);
        let fp = body_fingerprint("msg");
        let proof = proof_file_path(&file, "gpt:7");
        let before = vec![Turn { role: "user".into(), text: "hi".into() }];
        let attempting = encode(&State::Attempting {
            before: before.clone(), started_ms: 7,
            session: Some("s".into()), message_id: Some("gpt:7".into()),
            fingerprint: Some(fp.clone()), stage: Some("write_pending".into()),
            attempts: 1,
        });
        std::fs::write(&file, format!("gpt:7\t{attempting}\n")).unwrap();
        std::fs::write(&proof, format!(
            r#"{{"session":"s","message_id":"gpt:7","fingerprint":"{fp}","wrote":true,"readback":true,"stage":"maybe_submitted","pre_submit_users":[]}}"#)
        ).unwrap();
        let rt = Runtime::load(file.clone());
        assert!(matches!(rt.state_of("gpt:7"),
            Some(State::Recoverable { stage, .. })
                if stage == "maybe_submitted"));
        // Proof file missing after crash: Unknown maybe_submitted.
        let _ = std::fs::remove_file(&proof);
        let rt = Runtime::load(file.clone());
        assert!(matches!(rt.state_of("gpt:7"),
            Some(State::Unknown { stage: Some(stage), .. })
                if stage == "maybe_submitted"));
        // Persisted Recoverable(readback) + file maybe_submitted.
        let rec = encode(&State::Recoverable {
            before, started_ms: 7, session: "s".into(),
            message_id: "gpt:7".into(), fingerprint: fp.clone(),
            stage: "readback".into(), reason: "r".into(), attempts: 1,
        });
        std::fs::write(&file, format!("gpt:7\t{rec}\n")).unwrap();
        std::fs::write(&proof, format!(
            r#"{{"session":"s","message_id":"gpt:7","fingerprint":"{fp}","wrote":true,"readback":true,"stage":"maybe_submitted","pre_submit_users":[]}}"#)
        ).unwrap();
        let rt = Runtime::load(file.clone());
        assert!(matches!(rt.state_of("gpt:7"),
            Some(State::Recoverable { stage, .. })
                if stage == "maybe_submitted"));
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&proof);
    }
    #[test]
    fn proof_lifecycle_and_runtime_restore() {
        let file = tmp_state("proof-life");
        let _ = std::fs::remove_file(&file);
        let fp = body_fingerprint("msg");
        let proof = proof_file_path(&file, "gpt:7");
        let _ = std::fs::remove_file(&proof);
        std::fs::write(&proof, format!(
            r#"{{"session":"s","message_id":"gpt:7","fingerprint":"{fp}","wrote":true,"readback":true,"stage":"readback","pre_submit_users":[]}}"#)
        ).unwrap();
        // Runtime (no restart) restore before load(): load()
        // lifecycle deletes proof files with no live state.
        let unk = State::Unknown {
            before: vec![], first_unknown_ms: 1, reason: "x".into(),
            session: None, message_id: None, fingerprint: None,
            stage: None,
            attempts: 1,
        };
        assert!(matches!(
            Runtime::restore_proof_file(&file, "gpt:7", unk),
            State::Recoverable { attempts: 1, .. }));
        let rt = Runtime::load(file.clone());
        // Recreate proof deleted by load lifecycle (no live state).
        std::fs::write(&proof, format!(
            r#"{{"session":"s","message_id":"gpt:7","fingerprint":"{fp}","wrote":true,"readback":true,"stage":"readback","pre_submit_users":[]}}"#)
        ).unwrap();
        // ACK alone must not erase unresolved proof, even on restart.
        // Once disposal is verified the terminal commit removes it.
        assert!(rt.commit("gpt:7", Some(State::Recoverable {
            before: vec![], started_ms: 1, session: "s".into(),
            message_id: "gpt:7".into(), fingerprint: fp.clone(),
            stage: "readback".into(),
            reason: "x".into(), attempts: 3,
        })));
        assert!(proof.exists());
        let unresolved = State::Parked {
            before: vec![], first_unknown_ms: 1, reason: "clear_unresolved".into(),
            ack_confirmed: true, session: Some("s".into()),
            message_id: Some("gpt:7".into()), fingerprint: Some(fp.clone()),
            stage: Some("readback".into()), attempts: 6,
        };
        assert!(rt.commit("gpt:7", Some(unresolved.clone())));
        assert!(proof.exists());
        drop(rt);
        let rt = Runtime::load(file.clone());
        assert_eq!(rt.state_of("gpt:7"), Some(unresolved));
        assert!(proof.exists());
        assert!(rt.commit("gpt:7", Some(State::Parked {
            before: vec![], first_unknown_ms: 1,
            reason: "recovery_attempts_exhausted_draft_cleared".into(),
            ack_confirmed: true, session: Some("s".into()),
            message_id: Some("gpt:7".into()), fingerprint: Some(fp),
            stage: Some("readback".into()),
            attempts: 3,
        })));
        assert!(!proof.exists());
        let _ = std::fs::remove_file(&file);
    }
    #[test]
    fn load_restores_proof_file_only_for_unknown() {
        let file = tmp_state("proof-load");
        let _ = std::fs::remove_file(&file);
        let fp = body_fingerprint("msg");
        let mut proofs = vec![];
        for id in ["gpt:7", "gpt:8", "gpt:9"] {
            let p = proof_file_path(&file, id);
            let _ = std::fs::remove_file(&p);
            std::fs::write(&p, format!(
                r#"{{"session":"s","message_id":"{id}","fingerprint":"{fp}","wrote":true,"readback":true,"stage":"readback","pre_submit_users":[]}}"#)
            ).unwrap();
            proofs.push(p);
        }
        let before = vec![Turn { role: "user".into(), text: "hi".into() }];
        let content = format!("gpt:7\t{}\ngpt:8\t{}\ngpt:9\t{}\n",
            encode(&State::Unknown {
                before: before.clone(), first_unknown_ms: 7,
                reason: "echo_missing".into(), session: None,
                message_id: None, fingerprint: None, stage: None, attempts: 2,
            }),
            encode(&State::Attempting {
                before: before.clone(), started_ms: 8, session: None,
                message_id: None, fingerprint: None, stage: None, attempts: 0,
            }),
            encode(&State::Parked {
                before, first_unknown_ms: 9, reason: "x".into(),
                ack_confirmed: true, session: None,
                message_id: None, fingerprint: None, stage: None, attempts: 0,
            }));
        std::fs::write(&file, content).unwrap();
        let rt = Runtime::load(file.clone());
        // Unknown / Attempting lacking proof fields + valid proof
        // file -> Recoverable, attempts retained.
        assert!(matches!(rt.state_of("gpt:7"),
            Some(State::Recoverable { attempts: 2, .. })));
        assert!(matches!(rt.state_of("gpt:8"),
            Some(State::Recoverable { attempts: 0, .. })));
        // Historical Parked: never converted, no blind replay.
        assert!(matches!(rt.state_of("gpt:9"),
            Some(State::Parked { .. })));
        let _ = std::fs::remove_file(&file);
        for p in proofs { let _ = std::fs::remove_file(&p); }
    }
    #[test]
    fn parked_ack_persist_and_restart() {
        // ACK success path persists ack_confirmed=true and a
        // restart reloads Parked (never Delivered/replay).
        let file = tmp_state("parked-ack");
        let _ = std::fs::remove_file(&file);
        let rt = Runtime::load(file.clone());
        let parked = |ack: bool| State::Parked {
            before: vec![], first_unknown_ms: 1, reason: "x".into(),
            ack_confirmed: ack, session: Some("s".into()),
            message_id: Some("gpt:7".into()),
            fingerprint: Some(body_fingerprint("msg")),
            stage: Some("maybe_submitted".into()), attempts: 0 };
        assert!(rt.commit("gpt:7", Some(parked(false))));
        assert!(rt.commit("gpt:7", Some(parked(true))));
        let rt = Runtime::load(file.clone());
        assert!(matches!(rt.state_of("gpt:7"),
            Some(State::Parked { ack_confirmed: true, .. })));
        // Persist failure is explicit: unwritable state path
        // commit returns false and memory stays uncommitted.
        let bad = Runtime::load(file.with_file_name("no-such-dir-0115/state.txt"));
        assert!(!bad.commit("gpt:7", Some(parked(true))));
        assert!(bad.state_of("gpt:7").is_none());
        let _ = std::fs::remove_file(&file);
    }
    #[test]
    fn gate_exception_and_batch_merge() {
        // Minimized invalid snapshot: due only after 15s, GPT
        // only, retained turns required, 30s backoff.
        assert!(!gate_exception_due("gpt",false,3,90_000,0,104_999));
        assert!(gate_exception_due("gpt",false,3,90_000,0,105_000));
        assert!(!gate_exception_due("gpt",false,3,90_000,90_000,105_000));
        assert!(!gate_exception_due("muse",false,3,1_000,0,99_000));
        assert!(!gate_exception_due("gpt",true,3,1_000,0,99_000));
        assert!(!gate_exception_due("gpt",false,0,1_000,0,99_000));
        // Batch merge: order, boundaries, duplicates retained.
        let m=vec![(183,"a".to_string()),(185,"a".to_string()),
                   (190,"b".to_string())];
        let merged=merge_batch_body("gpt",&m);
        assert!(merged.starts_with("[Bridge backlog batch gpt:183-190 count=3]"));
        assert_eq!(merged.matches("--- seq=").count(),3);
        assert!(merged.find("seq=183").unwrap()
            <merged.find("seq=185").unwrap());
        // D08: merged body exact content, order, boundaries.
        let m3=vec![(11,"first".to_string()),(12,"second".to_string()),
                    (13,"third".to_string())];
        assert_eq!(merge_batch_body("gpt",&m3),
            "[Bridge backlog batch gpt:11-13 count=3]\n--- seq=11 ---\nfirst\n--- seq=12 ---\nsecond\n--- seq=13 ---\nthird\n");
        // Batch state round-trips (restart: ack cursor kept).
        let st=State::Batch{created:"c".into(),cutoff:190,
            members:vec![(183,"f1".into()),(185,"f2".into())],
            merged_fingerprint:"mf".into(),before:vec![],
            stage:"acking".into(),cursor:1,started_ms:7,
            reason:"prewrite_code=34:proof_mismatch".into(),attempts:1};
        assert_eq!(decode(&encode(&st),9),Some(st));
        // Legacy batch without reason/attempts decodes with
        // defaults and is treated as unknown (never dissolved
        // as proven-not-submitted).
        let legacy=r#"{"v":2,"state":"batch","created":"c","cutoff":190,"members":[[183,"f1"]],"merged_fingerprint":"mf","before":[],"stage":"failed_wait","cursor":0,"started_ms":7}"#;
        assert!(matches!(decode(legacy,9),
            Some(State::Batch{reason,attempts:0,..}) if reason.is_empty()));
    }
    #[test]
    fn pending_worker_stuck_threshold() {
        assert!(!pending_worker_stuck(0));
        assert!(!pending_worker_stuck(PENDING_READ_LIMIT_MS - 1));
        assert!(pending_worker_stuck(PENDING_READ_LIMIT_MS));
        assert!(pending_worker_stuck(600_000));
    }
    #[tokio::test]
    async fn pending_worker_released_only_after_real_finish() {
        // PR74: a started blocking worker that overruns is
        // never aborted to free its slot; repeated reap checks
        // (patrol cycles) keep it pending (no overlap, no
        // accumulation) until it really finishes, then the
        // JoinHandle is reaped and the slot frees exactly once.
        use std::sync::atomic::{AtomicUsize, Ordering};
        let started = Arc::new(AtomicUsize::new(0));
        let finished = Arc::new(AtomicUsize::new(0));
        let (s2, f2) = (started.clone(), finished.clone());
        let handle = tokio::task::spawn_blocking(move || {
            s2.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(400));
            f2.fetch_add(1, Ordering::SeqCst);
            7u32
        });
        let mut pending = Some(PendingWorker::new(handle));
        // Simulate many patrol cycles while worker runs: slot
        // never frees, no second worker is started by caller
        // because pending stays Some.
        for _ in 0..5 {
            assert!(!reap_pending_worker(&mut pending, "test").await);
            assert!(pending.is_some());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(started.load(Ordering::SeqCst), 1);
        // After real finish, reap frees the slot.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(reap_pending_worker(&mut pending, "test").await);
        assert!(pending.is_none());
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        // Reaping an empty slot is a no-op success.
        assert!(reap_pending_worker(&mut pending, "test").await);
    }
    #[tokio::test]
    async fn pending_workers_are_independent_per_operation() {
        // Reader stuck does not block Watch slot and vice versa:
        // separate PendingWorker slots reap independently.
        let slow = tokio::task::spawn_blocking(|| {
            std::thread::sleep(Duration::from_millis(400));
            "read"
        });
        let fast = tokio::task::spawn_blocking(|| "watch");
        let mut read_pending = Some(PendingWorker::new(slow));
        let mut watch_pending = Some(PendingWorker::new(fast));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(reap_pending_worker(&mut watch_pending, "watch").await);
        assert!(!reap_pending_worker(&mut read_pending, "read").await);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(reap_pending_worker(&mut read_pending, "read").await);
    }
    // ---- 0117 PR100 isolation: REAL subprocess fault injection ----
    // Fake AX worker script: counts starts, records its pid, hangs
    // (optionally ignoring SIGTERM to force SIGKILL escalation)
    // while the hang flag file exists; otherwise prints a valid
    // snapshot. Exercises the production Reader path end to end:
    // spawn_blocking -> GptAdapter::read_session_classified ->
    // run_worker_split 5s deadline -> terminate_worker
    // (SIGTERM group -> 2s grace -> SIGKILL group -> wait reap),
    // with the patrol PendingWorker slot held until real finish.
    fn fake_ax_worker(
        name: &str,
        ignore_term: bool,
    ) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "bridge2-0117-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (script, hang, starts, pidfile) = (
            dir.join("fake-ax.sh"), dir.join("hang"),
            dir.join("starts"), dir.join("pid"));
        let trap = if ignore_term { "trap '' TERM\n" } else { "" };
        std::fs::write(&script, format!(
            "#!/bin/sh\n\
             echo x >> '{starts}'\n\
             echo $$ > '{pid}'\n\
             if [ -f '{hang}' ]; then\n{trap}\
             while true; do sleep 0.05; done\n\
             fi\n\
             echo '[{{\"session\":\"s\",\"role\":\"user\",\"text\":\"hi\"}}]'\n",
            starts = starts.display(), pid = pidfile.display(),
            hang = hang.display(), trap = trap)).unwrap();
        std::fs::set_permissions(
            &script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (script, hang, starts, pidfile)
    }
    fn fake_adapter(script: &Path) -> GptAdapter {
        GptAdapter {
            ax_bin: script.to_path_buf(),
            sender_bin: script.to_path_buf(),
            bundle_id: "com.example.fake".into(),
            test_submissions: None,
        }
    }
    fn start_count(starts: &Path) -> usize {
        std::fs::read_to_string(starts)
            .map(|s| s.lines().count()).unwrap_or(0)
    }
    fn recorded_pid(pidfile: &Path) -> u32 {
        std::fs::read_to_string(pidfile).unwrap()
            .trim().parse().unwrap()
    }
    fn pid_alive(pid: u32) -> bool {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false)
    }
    #[tokio::test]
    async fn reader_real_subprocess_timeout_killed_reaped_recovers() {
        // Worker ignores SIGTERM: only SIGKILL escalation after the
        // 2s grace can end it. Patrol slot must stay pending (no
        // overlap, starts stays 1) across many reap cycles until
        // the subprocess is really dead and reaped; then clearing
        // the fault must restore reads, timed.
        let (script, hang, starts, pidfile) =
            fake_ax_worker("reader-kill", true);
        std::fs::write(&hang, "1").unwrap();
        let adapter = fake_adapter(&script);
        let t0 = std::time::Instant::now();
        let handle = tokio::task::spawn_blocking(move || {
            adapter.read_session_classified()
        });
        let mut pending = Some(PendingWorker::new(handle));
        // Wait for the subprocess to actually start.
        while start_count(&starts) == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(t0.elapsed() < Duration::from_secs(5),
                    "fake worker never started");
        }
        let pid = recorded_pid(&pidfile);
        assert!(pid_alive(pid), "hanging worker should be alive");
        // Patrol cycles during the fault: slot never frees early,
        // no second worker ever starts.
        let mut cycles = 0usize;
        while !reap_pending_worker(&mut pending, "isotest-read").await {
            cycles += 1;
            assert_eq!(start_count(&starts), 1,
                       "overlap: second worker started during fault");
            assert!(t0.elapsed() < Duration::from_secs(15),
                    "worker not terminated/reaped within bound");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let fault_ms = t0.elapsed().as_millis();
        // 5s deadline + 2s TERM grace (ignored) + SIGKILL + reap.
        assert!(fault_ms >= 5_000, "ended before deadline: {fault_ms}ms");
        assert!(fault_ms < 12_000, "reap too slow: {fault_ms}ms");
        assert!(!pid_alive(pid),
                "subprocess pid {pid} still alive after reap (zombie/leak)");
        assert_eq!(start_count(&starts), 1);
        eprintln!("0117 isotest reader fault_ms={fault_ms} \
                   patrol_cycles_held={cycles} pid={pid} reaped=true");
        // Fault clears: patrol recovers on the next read, timed
        // from fault removal to successful snapshot.
        std::fs::remove_file(&hang).unwrap();
        let t1 = std::time::Instant::now();
        let adapter = fake_adapter(&script);
        let turns = tokio::task::spawn_blocking(move || {
            adapter.read_session_classified()
        }).await.unwrap()
            .expect("read must recover after fault clears");
        let recovery_ms = t1.elapsed().as_millis();
        assert_eq!(turns.len(), 1);
        assert!(recovery_ms < 3_000, "recovery too slow: {recovery_ms}ms");
        assert_eq!(start_count(&starts), 2);
        eprintln!("0117 isotest reader recovery_ms={recovery_ms}");
        let _ = std::fs::remove_dir_all(script.parent().unwrap());
    }
    #[tokio::test]
    async fn continuous_fault_no_overlap_no_accumulation() {
        // Two consecutive hanging-Reader faults through the same
        // patrol slot (TERM-responsive worker: 5s deadline, then
        // group SIGTERM ends it). Each fault starts exactly one
        // subprocess, the previous pid is dead before the next
        // starts, and no process accumulates.
        let (script, hang, starts, pidfile) =
            fake_ax_worker("reader-repeat", false);
        std::fs::write(&hang, "1").unwrap();
        let mut pids = Vec::new();
        for round in 1..=2usize {
            let adapter = fake_adapter(&script);
            let t0 = std::time::Instant::now();
            let handle = tokio::task::spawn_blocking(move || {
                adapter.read_session_classified()
            });
            let mut pending = Some(PendingWorker::new(handle));
            while start_count(&starts) < round {
                tokio::time::sleep(Duration::from_millis(50)).await;
                assert!(t0.elapsed() < Duration::from_secs(5),
                        "round {round} worker never started");
            }
            let pid = recorded_pid(&pidfile);
            // No earlier worker may still be alive (no overlap).
            for old in &pids {
                assert!(!pid_alive(*old),
                        "round {round}: previous pid {old} still alive");
            }
            pids.push(pid);
            while !reap_pending_worker(&mut pending, "isotest-repeat").await {
                assert_eq!(start_count(&starts), round,
                           "round {round}: overlap start during fault");
                assert!(t0.elapsed() < Duration::from_secs(12),
                        "round {round}: not reaped within bound");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            assert!(!pid_alive(pid),
                    "round {round}: pid {pid} leaked after reap");
            eprintln!("0117 isotest repeat round={round} pid={pid} \
                       fault_ms={} starts={}",
                      t0.elapsed().as_millis(), start_count(&starts));
        }
        assert_eq!(start_count(&starts), 2);
        assert_ne!(pids[0], pids[1]);
        let _ = std::fs::remove_dir_all(script.parent().unwrap());
    }
    #[test]
    fn recoverable_stage_restart_keeps_press_boundary() {
        for stage in ["write_pending", "maybe_submitted"] {
            let state = State::Recoverable {
                before: vec![Turn { role: "user".into(), text: "a".into() }],
                started_ms: 1_000, session: "s".into(), message_id: "gpt:7".into(),
                fingerprint: body_fingerprint("msg"), stage: stage.into(),
                reason: "proof_file".into(), attempts: 1,
            };
            assert_eq!(decode(&encode(&state), 99_000).unwrap(), state);
        }
    }
    #[tokio::test]
    #[ignore]
    async fn g04_parked_deterministic() {
        use std::os::unix::fs::PermissionsExt;
        let url = std::env::var("BRIDGE_TEST_NATS").expect("isolated");
        assert!(!url.contains(":14222"));
        let telemetry = crate::telemetry::Telemetry::new(); crate::telemetry::init(telemetry.clone());
        let counts = |t: &Arc<crate::telemetry::Telemetry>| t.snapshot(None).4.get("gpt").cloned().unwrap_or_default();
        let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let dir = std::env::temp_dir().join(format!("bridge-g04park-{run}")); std::fs::create_dir_all(&dir).unwrap();
        let body1 = format!("G04PARK1-{run}"); let body2 = format!("G04PARK2-{run}");
        let fp = crate::gpt_adapter::body_fingerprint(&body1);
        let ax = dir.join("fake-ax.sh");
        std::fs::write(&ax, "#!/bin/sh\nprintf '%s\\n' '[{\"session\":\"s\",\"role\":\"user\",\"text\":\"before\"}]'\n").unwrap();
        let sender = dir.join("fake-sender.sh");
        std::fs::write(&sender, format!("#!/bin/sh\ncat > '{dir}/req.json'\necho x >> '{dir}/sender-starts'\nif grep -q PARK1 '{dir}/req.json'; then printf '%s\\n' '{{\"kind\":\"submit_not_taken\",\"draft_intact\":true,\"fresh\":true,\"presses\":1,\"wrote\":true,\"stage\":\"maybe_submitted\",\"session\":\"s\",\"message_id\":\"gpt:1\",\"fingerprint\":\"{fp}\"}}'; exit 35; fi\nprintf '%s\\n' '{{\"sent\":true,\"echo_confirmed\":true,\"ledger_fresh_echo\":true,\"ledger_echo_proof\":\"unique_user_tail\"}}'\n", dir = dir.display())).unwrap();
        let muse_cli = dir.join("fake-muse.sh");
        std::fs::write(&muse_cli, "#!/bin/sh\ncase \"$1\" in\nhistory) echo '[{\"role\":\"user\",\"text\":\"hi\"}]' ;;\nwatch) echo '{\"event\":\"task.status\",\"status\":\"idle\"}' ;;\nstatus) echo '{\"sessions\":1}' ;;\nthreads) echo '[{\"session_id\":\"sess-1\"}]' ;;\n*) echo '{}' ;;\nesac\n").unwrap();
        for f in [&ax, &sender, &muse_cli] { std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let stream = format!("AGENT_G04PARK_{run}");
        let ch = Arc::new(Channel::connect_stream(&url, &stream, None).await.expect("connect"));
        ch.publish_with_id("gpt", &body1, "muse", &body1).await.unwrap();
        ch.publish_with_id("gpt", &body2, "muse", &body2).await.unwrap();
        let _ = ch.consumer("gpt").await;
        let gpt = Arc::new(GptAdapter { ax_bin: ax.clone(), sender_bin: sender.clone(), bundle_id: "com.example.g04park".into(), test_submissions: None });
        let muse = Arc::new(crate::muse_adapter::MuseAdapter { cli: vec![muse_cli.to_string_lossy().into_owned()], session_id: "sess-1".into() });
        let file = tmp_state(&format!("g04park-{run}")); let _ = std::fs::remove_file(&file);
        let rt = Arc::new(Runtime::load(file.clone()));
        let hb = Arc::new(crate::heartbeat::Heartbeat::start(Duration::from_secs(5)).expect("hb"));
        let cancel = tokio_util::sync::CancellationToken::new();
        let task = { let (rt, hb, gpt, muse, ch, cancel, dir) = (rt.clone(), hb.clone(), gpt.clone(), muse.clone(), ch.clone(), cancel.clone(), dir.clone()); tokio::spawn(async move { rt.run_ticks(&hb, &gpt, &muse, &ch, 0, 5_000, cancel, dir).await; }) };
        let t0 = std::time::Instant::now(); let mut last = String::new();
        while t0.elapsed() < Duration::from_secs(150) { let c = counts(&telemetry); let info = ch.consumer_info("gpt").await; let starts = start_count(&dir.join("sender-starts")); let line = format!("t={} delivered={} ack={} parked={} unknown={} failed={} starts={} info={:?}", t0.elapsed().as_secs(), c.delivered, c.ack, c.parked, c.unknown, c.failed, starts, info); if line != last { eprintln!("g04park {line}"); last = line; } if info == Some((0, 0)) && c.delivered == 1 && c.parked == 1 { break; } tokio::time::sleep(Duration::from_secs(2)).await; }
        tokio::time::sleep(Duration::from_secs(12)).await;
        let c = counts(&telemetry); let starts = start_count(&dir.join("sender-starts"));
        eprintln!("g04park final delivered={} ack={} parked={} starts={} info={:?}", c.delivered, c.ack, c.parked, starts, ch.consumer_info("gpt").await);
        cancel.cancel(); let _ = tokio::time::timeout(Duration::from_secs(10), task).await;
        assert_eq!((c.delivered, c.ack, c.parked), (1, 2, 1));
        assert_eq!(ch.consumer_info("gpt").await, Some((0, 0)));
    }

    #[tokio::test]
    #[ignore]
    async fn t0124_own_draft_recovery_chain() {
        use std::os::unix::fs::PermissionsExt;
        let url = std::env::var("BRIDGE_TEST_NATS").expect("isolated");
        assert!(!url.contains(":14222"));
        let telemetry = crate::telemetry::Telemetry::new(); crate::telemetry::init(telemetry.clone());
        let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let dir = std::env::temp_dir().join(format!("bridge-t0124-{run}")); std::fs::create_dir_all(&dir).unwrap();
        let body1 = format!("T0124RESIDUE-{run}"); let body2 = format!("T0124NEXT-{run}");
        let fp = crate::gpt_adapter::body_fingerprint(&body1);
        let ax = dir.join("fake-ax.sh"); std::fs::write(&ax, format!("#!/bin/sh\nprintf '%s\\n' '[{{\"session\":\"s\",\"role\":\"user\",\"text\":\"before\"}},{{\"session\":\"s\",\"role\":\"user\",\"text\":\"{body1}\"}}]'\n")).unwrap();
        let sender = dir.join("fake-sender.sh");
        std::fs::write(&sender, format!("#!/bin/sh\ncat > '{dir}/req.json'\necho x >> '{dir}/starts'\nif grep -q clear_own_draft '{dir}/req.json'; then printf '%s\\n' '{{\"sent\":true,\"echo_confirmed\":true,\"ledger_fresh_echo\":true,\"ledger_echo_proof\":\"cleared\"}}'; exit 0; fi\nif [ ! -f '{dir}/cleared' ]; then touch '{dir}/cleared'; printf '%s\\n' '{{\"kind\":\"draft_blocked\",\"reason\":\"foreign_draft\",\"draft_fingerprint\":\"{fp}\"}}'; exit 34; fi\nprintf '%s\\n' '{{\"sent\":true,\"echo_confirmed\":true,\"ledger_fresh_echo\":true,\"ledger_echo_proof\":\"unique_user_tail\"}}'\n", dir=dir.display())).unwrap();
        let muse_cli = dir.join("fake-muse.sh"); std::fs::write(&muse_cli, "#!/bin/sh\ncase \"$1\" in\nhistory) echo '[{\"role\":\"user\",\"text\":\"hi\"}]' ;;\nwatch) echo '{\"event\":\"task.status\",\"status\":\"idle\"}' ;;\nstatus) echo '{\"sessions\":1}' ;;\nthreads) echo '[{\"session_id\":\"sess-1\"}]' ;;\n*) echo '{}' ;;\nesac\n").unwrap();
        for f in [&ax,&sender,&muse_cli] { std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let stream = format!("AGENT_T0124_{run}"); let ch = Arc::new(Channel::connect_stream(&url,&stream,None).await.unwrap());
        ch.publish_with_id("gpt",&body1,"muse",&body1).await.unwrap(); ch.publish_with_id("gpt",&body2,"muse",&body2).await.unwrap(); let _ = ch.consumer("gpt").await;
        let gpt = Arc::new(GptAdapter{ax_bin:ax.clone(),sender_bin:sender.clone(),bundle_id:"com.example.t0124".into(),test_submissions:None});
        let muse = Arc::new(crate::muse_adapter::MuseAdapter{cli:vec![muse_cli.to_string_lossy().into_owned()],session_id:"sess-1".into()});
        let file = tmp_state(&format!("t0124-{run}")); let _ = std::fs::remove_file(&file);
        let proof_path = proof_file_path(&file,"gpt:1");
        let rt = Arc::new(Runtime::load(file.clone()));
        rt.commit("gpt:1", Some(State::Parked{before:vec![Turn{role:"user".into(),text:"before".into()}],first_unknown_ms:now_ms(),reason:"maybe_submitted_unconfirmed".into(),ack_confirmed:true,session:Some("s".into()),message_id:Some("gpt:1".into()),fingerprint:Some(fp.clone()),stage:Some("maybe_submitted".into()),attempts:1}));
        std::fs::write(&proof_path, serde_json::json!({"async_write":false,"fingerprint":fp,"message_id":"gpt:1","pre_submit_users":["before"],"presses":null,"readback":true,"session":"s","stage":"maybe_submitted","submission_not_invoked":false,"wrote":true,"body":body1}).to_string()).unwrap();
        let hb = Arc::new(crate::heartbeat::Heartbeat::start(Duration::from_secs(5)).unwrap());
        let cancel = tokio_util::sync::CancellationToken::new();
        let task = { let (rt,hb,gpt,muse,ch,cancel,dir)=(rt.clone(),hb.clone(),gpt.clone(),muse.clone(),ch.clone(),cancel.clone(),dir.clone()); tokio::spawn(async move{rt.run_ticks(&hb,&gpt,&muse,&ch,0,5_000,cancel,dir).await;}) };
        tokio::time::sleep(Duration::from_secs(25)).await; cancel.cancel(); let _ = tokio::time::timeout(Duration::from_secs(10),task).await;
        let c = telemetry.snapshot(None).4.get("gpt").cloned().unwrap_or_default();
        eprintln!("t0124 proof_path={} exists={} read_none={:?} read_fp={:?} state_file={}",proof_path.display(),proof_path.exists(),crate::gpt_adapter::read_proof_file(&proof_path,"gpt:1",None).map(|p|p.stage),crate::gpt_adapter::read_proof_file(&proof_path,"gpt:1",Some(&fp)).map(|p|p.stage),file.display()); eprintln!("t0124 delivered={} ack={} info={:?} state={:?}",c.delivered,c.ack,ch.consumer_info("gpt").await,rt.states.lock().unwrap().get("gpt:1"));
        assert_eq!(ch.consumer_info("gpt").await, Some((0,0))); let rt2=Runtime::load(file.clone()); eprintln!("t0124 restart state={:?} proof_exists={}",rt2.states.lock().unwrap().get("gpt:1"),proof_path.exists()); assert!(matches!(rt2.states.lock().unwrap().get("gpt:1"),Some(State::Delivered))); assert!(!proof_path.exists());
    }
    #[tokio::test]
    #[ignore]
    async fn d3_isolated_auto_recovery_timing() {
        use std::os::unix::fs::PermissionsExt;
        let url = std::env::var("BRIDGE_TEST_NATS")
            .expect("BRIDGE_TEST_NATS must name an isolated NATS instance");
        assert!(!url.contains(":14222"), "refusing production NATS port: {url}");
        let token = std::env::var("BRIDGE_TEST_NATS_TOKEN").ok();
        let telemetry = crate::telemetry::Telemetry::new();
        crate::telemetry::init(telemetry.clone());
        assert!(Arc::ptr_eq(&telemetry, &crate::telemetry::global().unwrap()));
        let counts = |t: &Arc<crate::telemetry::Telemetry>| t.snapshot(None).4.get("gpt").cloned().unwrap_or_default();
        let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let dir = std::env::temp_dir().join(format!("bridge-d3-{run}"));
        std::fs::create_dir_all(&dir).unwrap();
        let fault = dir.join("fault");
        let ax_starts = dir.join("ax-starts");
        let muse_starts = dir.join("muse-starts");
        let overlap = dir.join("overlap");
        let ax = dir.join("fake-ax.sh");
        std::fs::write(&ax, format!("#!/bin/sh\necho x >> '{starts}'\nif ! mkdir '{dir}/ax-lock' 2>/dev/null; then echo overlap >> '{overlap}'; fi\nsleep 0.2\nrmdir '{dir}/ax-lock' 2>/dev/null\nif [ -f '{fault}' ]; then exit 1; fi\necho '[{{\"session\":\"s\",\"role\":\"user\",\"text\":\"before\"}}]'\n", starts = ax_starts.display(), dir = dir.display(), overlap = overlap.display(), fault = fault.display())).unwrap();
        let muse_cli = dir.join("fake-muse.sh");
        std::fs::write(&muse_cli, format!("#!/bin/sh\ncase \"$1\" in\nhistory) echo x >> '{starts}'; echo '[{{\"role\":\"user\",\"text\":\"hi\"}}]' ;;\nwatch) echo '{{\"event\":\"task.status\",\"status\":\"idle\"}}' ;;\nstatus) echo '{{\"sessions\":1}}' ;;\nthreads) echo '[{{\"id\":\"sess-1\"}}]' ;;\n*) echo '{{}}' ;;\nesac\n", starts = muse_starts.display())).unwrap();
        for f in [&ax, &muse_cli] { std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        std::fs::write(&fault, "1").unwrap();
        let stream = format!("AGENT_D3_RT_{run}");
        let ch = Arc::new(Channel::connect_stream(&url, &stream, token.as_deref()).await.expect("connect isolated"));
        let body = format!("d3-rt-{run}");
        ch.publish_with_id("gpt", &body, "muse", &body).await.unwrap();
        let _ = ch.consumer("gpt").await;
        let submissions = Arc::new(Mutex::new(Vec::<String>::new()));
        let gpt = Arc::new(GptAdapter { ax_bin: ax.clone(), sender_bin: ax.clone(), bundle_id: "com.example.d3".into(), test_submissions: Some(submissions.clone()) });
        let muse = Arc::new(crate::muse_adapter::MuseAdapter { cli: vec![muse_cli.to_string_lossy().into_owned()], session_id: "sess-1".into() });
        let file = tmp_state(&format!("d3-rt-{run}"));
        let _ = std::fs::remove_file(&file);
        let rt = Arc::new(Runtime::load(file.clone()));
        let hb = Arc::new(crate::heartbeat::Heartbeat::start(Duration::from_secs(5)).expect("heartbeat"));
        let seq0 = hb.status().sequence;
        let cancel = tokio_util::sync::CancellationToken::new();
        let task = { let (rt, hb, gpt, muse, ch, cancel, dir) = (rt.clone(), hb.clone(), gpt.clone(), muse.clone(), ch.clone(), cancel.clone(), dir.clone()); tokio::spawn(async move { rt.run_ticks(&hb, &gpt, &muse, &ch, 0, 5_000, cancel, dir).await; }) };
        let fault_start = std::time::Instant::now();
        while counts(&telemetry).patrol_fail < 6 { tokio::time::sleep(Duration::from_millis(200)).await; assert!(fault_start.elapsed() < Duration::from_secs(60), "patrol cycles did not advance under fault"); }
        let fault_secs = fault_start.elapsed().as_secs_f64();
        assert!(hb.status().sequence >= seq0 + 5, "heartbeat must advance during fault");
        assert!(start_count(&muse_starts) >= 5, "muse direction patrol must stay normal: {}", start_count(&muse_starts));
        assert!(submissions.lock().unwrap().is_empty(), "no submission while read fault persists");
        assert!(!overlap.exists(), "reader worker overlapped");
        let (pending, ack_pending) = ch.consumer_info("gpt").await.unwrap();
        assert_eq!(pending + ack_pending, 1, "message retained during fault pending={pending} ackPending={ack_pending}");
        let base = counts(&telemetry);
        let t0 = std::time::Instant::now();
        std::fs::remove_file(&fault).unwrap();
        let mut t_read = None; let mut t_delivered = None; let mut t_ack = None;
        while t0.elapsed() < Duration::from_secs(20) {
            let c = counts(&telemetry);
            if t_read.is_none() && c.patrol_ok > base.patrol_ok { t_read = Some(t0.elapsed()); }
            if t_delivered.is_none() && c.delivered > base.delivered { t_delivered = Some(t0.elapsed()); }
            if c.ack > base.ack { if let Some((0, 0)) = ch.consumer_info("gpt").await { t_ack = Some(t0.elapsed()); break; } }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (t_read, t_delivered, t_ack) = (t_read.expect("no patrol_ok after fault cleared"), t_delivered.expect("no delivered after fault cleared"), t_ack.expect("no ACK after fault cleared"));
        eprintln!("d3 fault_secs={fault_secs:.1} patrol_fail={} t_read_ms={} t_delivered_ms={} t_ack_ms={}", base.patrol_fail, t_read.as_millis(), t_delivered.as_millis(), t_ack.as_millis());
        assert!(t_delivered <= Duration::from_secs(10), "recovery beyond two patrol cycles: {t_delivered:?}");
        assert_eq!(submissions.lock().unwrap().len(), 1, "exactly one submission, no duplicate");
        assert!(submissions.lock().unwrap()[0].contains(&body));
        assert!(!overlap.exists(), "reader worker overlapped");
        cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(10), task).await;
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[tokio::test]
    #[ignore]
    async fn n01_isolated_blocked_nudge_no_burst() {
        use std::os::unix::fs::PermissionsExt;
        let url = std::env::var("BRIDGE_TEST_NATS")
            .expect("BRIDGE_TEST_NATS must name an isolated NATS instance");
        assert!(!url.contains(":14222"), "refusing production NATS port: {url}");
        std::env::set_var("BRIDGE_PM_NUDGE", "1");
        let token = std::env::var("BRIDGE_TEST_NATS_TOKEN").ok();
        let telemetry = crate::telemetry::Telemetry::new();
        crate::telemetry::init(telemetry.clone());
        assert!(Arc::ptr_eq(&telemetry, &crate::telemetry::global().unwrap()));
        let counts = |t: &Arc<crate::telemetry::Telemetry>| t.snapshot(None).4.get("gpt").cloned().unwrap_or_default();
        let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let dir = std::env::temp_dir().join(format!("bridge-n01-{run}"));
        std::fs::create_dir_all(&dir).unwrap();
        let fault = dir.join("fault");
        let reply = dir.join("reply");
        let ax_starts = dir.join("ax-starts");
        let muse_starts = dir.join("muse-starts");
        let overlap = dir.join("overlap");
        let ax = dir.join("fake-ax.sh");
        std::fs::write(&ax, format!("#!/bin/sh\nsleep 0.2\nif [ -f '{fault}' ]; then exit 1; fi\nif [ -f '{reply}' ]; then printf '%s\\n' '[{{\"session\":\"s\",\"role\":\"user\",\"text\":\"before\"}},{{\"session\":\"s\",\"role\":\"assistant\",\"text\":\"BRIDGE-BEGIN-MUSE\\nlegal-reply\\nBRIDGE-END-MUSE\"}}]'; else printf '%s\\n' '[{{\"session\":\"s\",\"role\":\"user\",\"text\":\"before\"}}]'; fi\n", fault = fault.display(), reply = reply.display())).unwrap();
        let muse_cli = dir.join("fake-muse.sh");
        std::fs::write(&muse_cli, format!("#!/bin/sh\ncase \"$1\" in\nhistory) echo x >> '{starts}'; printf '[{{\"role\":\"user\",\"text\":\"hi\"}}'; if [ -f '{dir}/muse-sent' ]; then while IFS= read -r l; do printf ',{{\"role\":\"user\",\"text\":\"%s\"}}' \"$l\"; done < '{dir}/muse-sent'; fi; echo ']' ;;\nsend) for a in \"$@\"; do last=\"$a\"; done; echo \"$last\" >> '{dir}/muse-sent'; echo ok ;;\nwatch) echo '{{\"event\":\"task.status\",\"status\":\"idle\"}}'; echo '{{\"event\":\"agent.status\",\"status\":\"online\"}}' ;;\nstatus) echo '{{\"sessions\":1}}' ;;\nthreads) echo '[{{\"session_id\":\"sess-1\"}}]' ;;\n*) echo '{{}}' ;;\nesac\n", starts = muse_starts.display(), dir = dir.display())).unwrap();
        for f in [&ax, &muse_cli] { std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        std::fs::write(&fault, "1").unwrap();
        let stream = format!("AGENT_N01_RT_{run}");
        let ch = Arc::new(Channel::connect_stream(&url, &stream, token.as_deref()).await.expect("connect isolated"));
        let body = format!("n01-rt-{run}");
        ch.publish_with_id("gpt", &body, "muse", &body).await.unwrap();
        let mbody = format!("n01-muse-{run}");
        ch.publish_with_id("muse", &mbody, "gpt", &mbody).await.unwrap();
        let _ = ch.consumer("gpt").await;
        let _ = ch.consumer("muse").await;
        let submissions = Arc::new(Mutex::new(Vec::<String>::new()));
        let gpt = Arc::new(GptAdapter { ax_bin: ax.clone(), sender_bin: ax.clone(), bundle_id: "com.example.n01".into(), test_submissions: Some(submissions.clone()) });
        let muse = Arc::new(crate::muse_adapter::MuseAdapter { cli: vec![muse_cli.to_string_lossy().into_owned()], session_id: "sess-1".into() });
        let file = tmp_state(&format!("n01-rt-{run}"));
        let _ = std::fs::remove_file(&file);
        let rt = Arc::new(Runtime::load(file.clone()));
        rt.note_delivered("gpt");
        let hb = Arc::new(crate::heartbeat::Heartbeat::start(Duration::from_secs(5)).expect("heartbeat"));
        let seq0 = hb.status().sequence;
        let cancel = tokio_util::sync::CancellationToken::new();
        let task = { let (rt, hb, gpt, muse, ch, cancel, dir) = (rt.clone(), hb.clone(), gpt.clone(), muse.clone(), ch.clone(), cancel.clone(), dir.clone()); tokio::spawn(async move { rt.run_ticks(&hb, &gpt, &muse, &ch, 0, 5_000, cancel, dir).await; }) };
        let nudges = |s: &Arc<Mutex<Vec<String>>>| s.lock().unwrap().iter().filter(|b| b.trim() == "继续").count();
        let blocked_start = std::time::Instant::now();
        tokio::time::sleep(Duration::from_secs(92)).await;
        let blocked_secs = blocked_start.elapsed().as_secs_f64();
        assert!(submissions.lock().unwrap().is_empty(), "no gpt submission while blocked: {:?}", submissions.lock().unwrap());
        let muse_counts = counts(&telemetry);
        let _ = muse_counts;
        let mc = telemetry.snapshot(None).4.get("muse").cloned().unwrap_or_default();
        assert!(mc.patrol_ok >= 10, "muse patrol_ok growth: {}", mc.patrol_ok);
        assert!(mc.delivered >= 1 && mc.ack >= 1, "muse delivered/ack: {}/{}", mc.delivered, mc.ack);
        assert_eq!(ch.consumer_info("muse").await, Some((0, 0)), "muse queue drained");
        let t0 = std::time::Instant::now();
        std::fs::remove_file(&fault).unwrap();
        let delivered_base = counts(&telemetry).delivered;
        let mut normal_at = None;
        let mut nudge_times: Vec<Duration> = vec![]; let mut last_nudge_records: Vec<u64> = Vec::new();
        let mut seen = 0usize;
        while t0.elapsed() < Duration::from_secs(110) && nudge_times.len() < 2 {
            if normal_at.is_none() && counts(&telemetry).delivered > delivered_base { normal_at = Some(t0.elapsed()); }
            let n = nudges(&submissions);
            if n > seen { seen = n; nudge_times.push(t0.elapsed()); if let Some(v) = rt.last_nudge_ms.lock().unwrap().get("gpt").copied() { if last_nudge_records.last() != Some(&v) { last_nudge_records.push(v); } } }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(nudge_times.len(), 2, "nudges after recovery: {nudge_times:?} subs={:?}", submissions.lock().unwrap());
        let gap = nudge_times[1] - nudge_times[0];
        assert!(last_nudge_records.len() >= 2 && last_nudge_records[1] - last_nudge_records[0] >= 30_000, "burst catch-up last_nudge records {last_nudge_records:?} sampled gap {gap:?}");
        let subs = submissions.lock().unwrap().clone();
        assert_eq!(subs.iter().filter(|b| b.contains(&body)).count(), 1, "queued normal once: {subs:?}");
        let gpt_ok_before = counts(&telemetry).patrol_ok;
        let published_before = telemetry.snapshot(None).4.get("muse").map(|c| c.published).unwrap_or(0);
        let muse_delivered_before = telemetry.snapshot(None).4.get("muse").map(|c| c.delivered).unwrap_or(0);
        let muse_ack_before = telemetry.snapshot(None).4.get("muse").map(|c| c.ack).unwrap_or(0);
        std::fs::write(&reply, "1").unwrap();
        tokio::time::sleep(Duration::from_secs(40)).await;
        assert!(rt.awaiting_reply.lock().unwrap().as_deref() != Some("gpt"), "awaiting cleared: {:?} gpt_ok={} gpt_fail={} muse_delivered={}", rt.awaiting_reply.lock().unwrap(), counts(&telemetry).patrol_ok, counts(&telemetry).patrol_fail, telemetry.snapshot(None).4.get("muse").map(|c| c.delivered).unwrap_or(0));
        assert!(counts(&telemetry).patrol_ok > gpt_ok_before, "patrol continues after reply");
        assert!(telemetry.snapshot(None).4.get("muse").map(|c| c.published).unwrap_or(0) > published_before, "legal reply published");
        assert!(telemetry.snapshot(None).4.get("muse").map(|c| c.delivered).unwrap_or(0) > muse_delivered_before, "muse delivered growth");
        assert!(telemetry.snapshot(None).4.get("muse").map(|c| c.ack).unwrap_or(0) > muse_ack_before, "muse ack growth");
        assert_eq!(nudges(&submissions), 2, "legal reply stops nudging: {:?}", submissions.lock().unwrap());
        let normal_at = normal_at.expect("normal delivered time");
        assert!(nudge_times[0] >= Duration::from_millis(29500) && nudge_times[0] > normal_at, "first nudge from new eligibility, not history burst: normal={normal_at:?} nudge1={:?}", nudge_times[0]);
        eprintln!("n01 blocked_secs={blocked_secs:.1} nudge1_ms={} nudge2_ms={} gap_ms={} normal_ms={} muse_patrol_ok={} muse_delivered={} muse_ack={}", nudge_times[0].as_millis(), nudge_times[1].as_millis(), gap.as_millis(), normal_at.as_millis(), mc.patrol_ok, mc.delivered, mc.ack);
        cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(10), task).await;
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[tokio::test]
    #[ignore]
    async fn d08_runtime_isolated_batch_merge() {
        // D08 Runtime isolation: real deliver_one /
        // deliver_batch_head against an isolated NATS stream
        // and isolated state file; sender boundary is the
        // cfg(test) double recording submitted bodies. No
        // real session, no production queue, no forged Batch.
        let url = std::env::var("BRIDGE_TEST_NATS")
            .expect("BRIDGE_TEST_NATS must name an isolated NATS instance");
        assert!(!url.contains(":14222"),
            "refusing production NATS port: {url}");
        let token = std::env::var("BRIDGE_TEST_NATS_TOKEN").ok();
        // F01: real telemetry in this isolated test process
        // so consumed counting is asserted directly.
        let telemetry = crate::telemetry::Telemetry::new();
        crate::telemetry::init(telemetry.clone());
        assert!(Arc::ptr_eq(&telemetry,
            &crate::telemetry::global().unwrap()));
        let consumed = |t: &Arc<crate::telemetry::Telemetry>|
            t.snapshot(None).4.get("gpt")
                .map(|c| c.consumed).unwrap_or(0);
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let stream = format!("AGENT_D08_RT_{run}");
        let ch = Channel::connect_stream(&url, &stream, token.as_deref())
            .await.expect("connect isolated");
        let mut seqs = Vec::new();
        for i in 0..3 {
            let r = ch.publish_with_id("gpt",
                &format!("d08-rt-{run}-{i}"), "muse",
                &format!("d08-rt-{run}-{i}")).await.unwrap();
            assert!(!r.duplicate);
            seqs.push(r.sequence);
        }
        let submissions = Arc::new(Mutex::new(Vec::<String>::new()));
        let gpt = Arc::new(GptAdapter {
            ax_bin: PathBuf::from("/nonexistent-ax"),
            sender_bin: PathBuf::from("/nonexistent-sender"),
            bundle_id: "com.example.d08".into(),
            test_submissions: Some(submissions.clone()),
        });
        let muse = Arc::new(crate::muse_adapter::MuseAdapter {
            cli: vec![], session_id: String::new() });
        let file = tmp_state(&format!("d08-rt-{run}"));
        let _ = std::fs::remove_file(&file);
        let rt = Runtime::load(file.clone());
        // Invalid snapshot: real note_blocked() via fresh gate,
        // zero submissions.
        let snap = Arc::new(Mutex::new(Snapshot {
            valid: false, observed_at_ms: now_ms(),
            last_changed_at_ms: now_ms(),
            ..Snapshot::default() }));
        let r = rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 15_000).await;
        assert!(matches!(r, DeliverResult::Waiting), "blocked: {r:?}");
        assert!(submissions.lock().unwrap().is_empty(),
            "no submission while snapshot invalid");
        assert!(rt.blocked_head.lock().unwrap().contains_key("gpt"),
            "note_blocked must record the head");
        assert_eq!(consumed(&telemetry), 1,
            "head consumed once on first fetch");
        // Blocked over the 10s batch threshold, then recover.
        tokio::time::sleep(Duration::from_millis(10_500)).await;
        {
            let mut s = snap.lock().unwrap();
            s.valid = true;
            s.observed_at_ms = now_ms();
            s.last_changed_at_ms = now_ms();
            s.turns = vec![Turn { role: "user".into(),
                text: "before".into() }];
        }
        let r = rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 15_000).await;
        assert!(matches!(r, DeliverResult::Waiting), "batch submit: {r:?}");
        {
            let subs = submissions.lock().unwrap();
            assert_eq!(subs.len(), 1, "exactly one merged submission");
            let merged = &subs[0];
            assert!(merged.contains("count=3"), "merged={merged}");
            let pos: Vec<usize> = (0..3).map(|i|
                merged.find(&format!("d08-rt-{run}-{i}"))
                    .expect("member present")).collect();
            assert!(pos[0] < pos[1] && pos[1] < pos[2],
                "member order preserved: {pos:?}");
            for seq in &seqs {
                assert!(merged.contains(&format!("--- seq={seq} ---")));
            }
        }
        assert_eq!(consumed(&telemetry), 1,
            "head redelivery must not recount consumed");
        // Batch state formed by production code, stage acking.
        assert!(matches!(rt.state_of("batch:gpt"),
            Some(State::Batch { stage, .. }) if stage == "acking"));
        // Member-by-member ACK through deliver_batch_head.
        // The head fetch is held unacked, so each member
        // arrives on ack_wait (2s) redelivery; poll bounded.
        let mut acked = 0;
        for _ in 0..40 {
            if acked >= 3 { break; }
            match rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 15_000).await {
                DeliverResult::Done => acked += 1,
                DeliverResult::Idle | DeliverResult::Waiting =>
                    tokio::time::sleep(Duration::from_millis(300)).await,
                other => panic!("member ack: {other:?}"),
            }
        }
        assert_eq!(acked, 3, "all three members ACKed in order");
        assert!(rt.state_of("batch:gpt").is_none(),
            "batch cleared after final ACK");
        assert_eq!(submissions.lock().unwrap().len(), 1,
            "merged body never resubmitted");
        assert_eq!(consumed(&telemetry), 3,
            "each member consumed exactly once");
        let (pending, ack_pending) = ch.consumer_info("gpt").await
            .expect("consumer info");
        assert_eq!((pending, ack_pending), (0, 0),
            "pending/ackPending drained");
        let r = rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 15_000).await;
        assert!(matches!(r, DeliverResult::Idle), "queue idle: {r:?}");
        assert_eq!(consumed(&telemetry), 3,
            "consumed stable after drain");
        let _ = std::fs::remove_file(&file);
    }
    #[tokio::test]
    #[ignore]
    async fn v0121_isolated_stop_start() {
        let url = std::env::var("BRIDGE_TEST_NATS")
            .expect("BRIDGE_TEST_NATS must name an isolated NATS instance");
        assert!(!url.contains(":14222"), "refusing production NATS port: {url}");
        let token = std::env::var("BRIDGE_TEST_NATS_TOKEN").ok();
        let telemetry = crate::telemetry::Telemetry::new();
        crate::telemetry::init(telemetry.clone());
        let consumed = |t: &Arc<crate::telemetry::Telemetry>|
            t.snapshot(None).4.get("gpt")
                .map(|c| c.consumed).unwrap_or(0);
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let dir = std::env::temp_dir().join(format!("v0121-{run}"));
        std::fs::create_dir_all(&dir).unwrap();
        let pref = dir.join("bridge.toml");
        std::fs::write(&pref, "nudge_enabled=true\n").unwrap();
        let stream = format!("AGENT_V0121_{run}");
        let ch = Channel::connect_stream(&url, &stream, token.as_deref())
            .await.expect("connect isolated");
        for i in 0..2 {
            let r = ch.publish_with_id("gpt", &format!("v0121-{run}-{i}"),
                "muse", &format!("v0121-{run}-{i}")).await.unwrap();
            assert!(!r.duplicate);
        }
        let submissions = Arc::new(Mutex::new(Vec::<String>::new()));
        let gpt = Arc::new(GptAdapter {
            ax_bin: PathBuf::from("/nonexistent-ax"),
            sender_bin: PathBuf::from("/nonexistent-sender"),
            bundle_id: "com.example.v0121".into(),
            test_submissions: Some(submissions.clone()),
        });
        let muse = Arc::new(crate::muse_adapter::MuseAdapter {
            cli: vec![], session_id: String::new() });
        let file = tmp_state(&format!("v0121-{run}"));
        let _ = std::fs::remove_file(&file);
        let rt = Runtime::load(file.clone());
        let snap = Arc::new(Mutex::new(Snapshot {
            valid: true, observed_at_ms: now_ms(),
            last_changed_at_ms: now_ms(),
            turns: vec![Turn { role: "user".into(), text: "before".into() }],
            ..Snapshot::default() }));
        // Create durable consumer before stopping so
        // pending is observable (no fetch).
        let _ = ch.consumer("gpt").await.expect("consumer");
        let (p0, a0) = ch.consumer_info("gpt").await.expect("info");
        assert_eq!((p0, a0), (2, 0), "pre-stop pending");
        let inflight = crate::collaboration::enter()
            .expect("enter while running");
        crate::collaboration::set(&dir, true).unwrap();
        assert_eq!(crate::collaboration::effective(), "stopping",
            "in-flight guard held: stopping");
        assert!(crate::collaboration::enter().is_none(),
            "new enter refused while stopping");
        drop(inflight);
        assert_eq!(crate::collaboration::effective(), "stopped",
            "guard released: stopped");
        assert!(crate::collaboration::enter().is_none(),
            "reader/watch guard closed while stopped");
        let mut hb = crate::heartbeat::Heartbeat::start(
            Duration::from_secs(1)).unwrap();
        let mut ticks = hb.subscribe().unwrap();
        let mut tick_count = 0u64;
        let t0 = std::time::Instant::now();
        while t0.elapsed() < Duration::from_secs(40) {
            for mode in ["1", "0"] {
                std::env::set_var("BRIDGE_PM_NUDGE", mode);
                rt.maybe_nudge("gpt", &ch, &gpt, &muse, &snap, 5_000).await;
                rt.maybe_nudge("muse", &ch, &gpt, &muse, &snap, 5_000).await;
            }
            // Production loop guard: no enter, no fetch.
            if let Some(_g) = crate::collaboration::enter() {
                let _ = rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 5_000).await;
                panic!("enter must be refused while stopped");
            }
            assert!(submissions.lock().unwrap().is_empty(),
                "zero forwarding/nudge while stopped");
            loop { match ticks.try_recv() { Ok(_) => tick_count += 1, Err(tokio::sync::broadcast::error::TryRecvError::Lagged(n)) => tick_count += n, Err(_) => break } }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        loop { match ticks.try_recv() { Ok(_) => tick_count += 1, Err(tokio::sync::broadcast::error::TryRecvError::Lagged(n)) => tick_count += n, Err(_) => break } }
        assert!(tick_count >= 30, "heartbeat ticks={tick_count}");
        let (pending, ack_pending) = ch.consumer_info("gpt").await.unwrap();
        assert_eq!((pending, ack_pending), (2, 0),
            "zero consumption while stopped");
        assert_eq!(consumed(&telemetry), 0,
            "consumed unchanged while stopped");
        eprintln!("v0121 V01 stopped_secs={} ticks={tick_count} pending={pending}",
            t0.elapsed().as_secs());
        assert!(crate::collaboration::load(&dir));
        assert!(crate::collaboration::is_stopped());
        crate::collaboration::set(&dir, false).unwrap();
        assert_eq!(crate::collaboration::effective(), "running");
        assert!(crate::collaboration::enter().is_some(),
            "enter allowed after recovery");
        assert_eq!(std::fs::read_to_string(&pref).unwrap(),
            "nudge_enabled=true\n", "nudge preference unchanged");
        let mut done = 0;
        for _ in 0..60 {
            if done >= 2 { break; }
            { snap.lock().unwrap().observed_at_ms = now_ms(); }
            match rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 5_000).await {
                DeliverResult::Done => done += 1,
                DeliverResult::Idle | DeliverResult::Waiting =>
                    tokio::time::sleep(Duration::from_millis(300)).await,
                other => panic!("resume deliver: {other:?}"),
            }
        }
        assert_eq!(done, 2, "both backlog members delivered");
        {
            let subs = submissions.lock().unwrap();
            let joined = subs.join("\n");
            for i in 0..2 {
                assert_eq!(joined.matches(&format!("v0121-{run}-{i}")).count(), 1,
                    "member {i} delivered exactly once: {subs:?}");
            }
            assert!(joined.find(&format!("v0121-{run}-0")).unwrap()
                < joined.find(&format!("v0121-{run}-1")).unwrap(),
                "order preserved: {subs:?}");
        }
        let (pending, ack_pending) = ch.consumer_info("gpt").await.unwrap();
        assert_eq!((pending, ack_pending), (0, 0), "ACK drained");
        let subs_before = submissions.lock().unwrap().len();
        let r = rt.deliver_one(&ch, "gpt", &gpt, &muse, &snap, 5_000).await;
        assert!(matches!(r, DeliverResult::Idle), "idle after drain: {r:?}");
        assert_eq!(submissions.lock().unwrap().len(), subs_before,
            "no resubmission after drain");
        eprintln!("v0121 V03 done={done} submissions={} pending=0 ack_pending=0", submissions.lock().unwrap().len());
        hb.shutdown().await.unwrap();
        crate::collaboration::set(&dir, false).unwrap();
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn recovery_press_claimed_once() {
        let dir = std::env::temp_dir().join(format!("bridge-recpress-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = dir.join("state.txt");
        assert!(claim_recovery_press(&state, "gpt:99"));
        assert!(!claim_recovery_press(&state, "gpt:99"));
        assert!(claim_recovery_press(&state, "gpt:100"));
    }
    #[test]
    fn draft_probes_preserved_across_patrols() {
        let s = Some(State::Failed { attempts: 1, reason: "foreign_draft_wait".into(), draft_probes: 3 });
        assert_eq!(preserved_draft_probes(&s), 3);
        assert_eq!(preserved_draft_probes(&None), 0);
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
