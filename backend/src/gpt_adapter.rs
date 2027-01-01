//! GPT Agent Adapter (0205): AX read/send contract per DESIGN-BASELINE ch.7.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Turn {
    pub role: String,
    pub text: String,
}
/// One recovery rule for the scheduler and the final native press/clear scan.
pub fn history_continuous(before: &[Turn], rows: &[Turn]) -> bool {
    // Only unique continuous sliding window with NO new user
    // input: current user texts must be a suffix of before's,
    // occurring exactly once. New user B, no overlap, or
    // ambiguity -> no press/clear (read-only reconcile).
    let before_users: Vec<&str> = before.iter()
        .filter(|r| r.role == "user").map(|r| r.text.as_str()).collect();
    let rows_users: Vec<&str> = rows.iter()
        .filter(|r| r.role == "user").map(|r| r.text.as_str()).collect();
    // Anchorless on either side is never continuous.
    if rows_users.is_empty() || before_users.is_empty() { return false; }
    if rows_users.len() > before_users.len()
        || !before_users.ends_with(&rows_users) { return false; }
    before_users.windows(rows_users.len())
        .filter(|w| *w == rows_users.as_slice()).count() == 1
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AdapterState {
    Idle,
    Busy,
    Unknown,
}
/// 0116 structured patrol-read classification. Unknown is never
/// counted as a real consecutive failure.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadOutcome { Busy, Failure(String), Unknown(String) }
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum AdapterError {
    #[error("busy")]
    Busy,
    #[error("draft not empty")]
    DraftNotEmpty,
    #[error("readback mismatch")]
    ReadbackMismatch,
    #[error("unknown delivery")]
    Unknown,
    /// Worker actually ran and exceeded its deadline (killed/reaped).
    /// Reader classification counts this as one real failure;
    /// Sender path maps it back to Unknown (old protocol).
    #[error("worker timeout")]
    Timeout,
    #[error("worker failed code={0} out={1}")]
    WorkerFailed(i32, String),
}
pub fn parse_frames(text: &str, target: &str) -> Vec<String> {
    let begin = format!("BRIDGE-BEGIN-{target}");
    let end = format!("BRIDGE-END-{target}");
    let mut out = vec![];
    let mut cur: Option<Vec<&str>> = None;
    for line in text.lines() {
        let l = line.trim().trim_end_matches('\\');
        if l == begin {
            cur = Some(vec![])
        } else if l == end {
            if let Some(c) = cur.take() {
                out.push(c.join("\n"))
            }
        } else if let Some(c) = &mut cur {
            c.push(line)
        }
    }
    out
}
pub fn recent_turns(turns: &[Turn]) -> &[Turn] {
    let n = turns.len().saturating_sub(5);
    &turns[n..]
}
pub fn check_send(
    state: AdapterState,
    draft: &str,
    readback: &str,
    body: &str,
) -> Result<(), AdapterError> {
    if state == AdapterState::Unknown {
        return Err(AdapterError::Unknown);
    }
    if !draft.trim().is_empty() {
        return Err(AdapterError::DraftNotEmpty);
    }
    if readback != body {
        return Err(AdapterError::ReadbackMismatch);
    }
    Ok(())
}
pub fn confirm_delivery(before: &[Turn], after: &[Turn], body: &str) -> bool {
    // Uniquely continuous history. The initial snapshot must
    // establish a real boundary; visible historical text is not an echo.
    if before.is_empty() || before == after || body.trim().is_empty() {
        return false;
    }
    // F02 contains: AX row may wrap body with markers/whitespace.
    // Session identity is caller-bound; here retain new-message
    // uniqueness: contains-count +1 and exactly one new user.
    let count = |rows: &[Turn]| rows.iter()
        .filter(|r| r.role == "user" && r.text.contains(body.trim())).count();
    let mut prefix = 0;
    let mut overlaps = (1..=before.len().min(after.len()))
        .filter(|&n| before[before.len()-n..] == after[..n]);
    let overlap = overlaps.next();
    if overlaps.next().is_some() {
        return false;
    }
    let boundary = if overlap == Some(before.len()) {
        before.len()
    } else if after.len() > before.len() {
        let mut expanded = after.windows(before.len()).enumerate()
            .filter(|(_, w)| *w == before);
        if let Some((i, _)) = expanded.next() {
            if overlap.is_some() || expanded.next().is_some() {
                return false;
            }
            // The reader may expose older rows outside the original
            // patrol window. Compare only the uniquely aligned interval.
            prefix = i;
            i + before.len()
        } else if let Some(n) = overlap {
            n
        } else {
            return false;
        }
    } else if let Some(n) = overlap {
        n
    } else {
        return false;
    };
    if count(&after[prefix..]) != count(before) + 1 { return false; }
    let mut users = after[boundary..].iter().filter(|r| r.role == "user");
    users.next().is_some_and(|r| r.text.contains(body.trim())) && users.next().is_none()
}

// Real AX integration: reuses the proven native workers (bridge-ax for
// session read, bridge-gpt-send for guarded send + echo) via stdin/stdout
// JSON, same protocol as the 1.0 PM. Identity = bundle id + non-empty
// session rows; ordinary sends require a free or proven own draft,
// receipt sent+echo_confirmed, then fresh_echo re-read confirmation.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[derive(Debug, Clone)]
pub struct GptAdapter {
    pub ax_bin: PathBuf,
    pub sender_bin: PathBuf,
    pub bundle_id: String,
    /// D08 test double at the sender boundary: when set,
    /// send_recover_proof records the exact submitted body
    /// and returns Delivered without touching a real session.
    /// Compiled out of production builds.
    #[cfg(test)]
    pub test_submissions:
        Option<std::sync::Arc<std::sync::Mutex<Vec<String>>>>,
}
/// Bounded subprocess (D05): on timeout the whole process group
/// is killed and reaped, never just the waiting future.
// Only forward fixed-format press diagnostics, never arbitrary worker output.
fn press_diagnostic(line: &str) -> bool {
    // Accept PR91 sender formats (press_intent/press_result/postpress/
    // history_changed_proceed/fresh_scan_*/refuse/force_restore_*/
    // restore_state_done) and legacy prepress. Fixed keys only,
    // message_id required, never body text. ax.m force_restore/
    // rollback/restore_state lines carry no message_id: accept
    // only if every token is key=value (fixed enums/numbers).
    let mut parts = line.split_ascii_whitespace();
    if parts.next() != Some("sender") { return false; }
    let name = parts.next();
    let rest: Vec<&str> = parts.collect();
    if matches!(name, Some("force_restore"|"force_restore_rollback"|"restore_state")) {
        return !rest.is_empty() && rest.iter().all(|t| t.contains('='));
    }
    if !matches!(name, Some("async_maybe"|"prepress_scan"|"press"|"press_intent"|"prepress"|"press_result"|"postpress"|"history_changed_proceed"|"fresh_scan_failed"|"fresh_scan_mismatch"|"refuse"|"force_restore_ok"|"force_restore_failed"|"restore_state_done"|"proof_mismatch")) { return false; }
    rest.iter().any(|t| t.strip_prefix("message_id=")
        .is_some_and(|id| id.starts_with("gpt:") || id.starts_with("nudge:gpt:") || id.starts_with("batch:gpt")))
        && rest.iter().all(|t| t.contains('='))
}
/// Worker result with stdout/stderr kept separate. Sender callers
/// only ever see stdout bytes (original protocol, parse_35/exit16
/// JSON untouched); stderr stays separate from receipt parsing.
struct WorkerOut { stdout: String, stderr: String, code: Option<i32> }
fn run_worker(
    bin: &PathBuf,
    bundle: &str,
    input: &str,
    timeout_secs: u64,
) -> Result<String, AdapterError> {
    // Original Sender protocol: WorkerFailed carries stdout only.
    match run_worker_split(bin, bundle, input, timeout_secs) {
        Ok(o) if o.code == Some(0) => Ok(o.stdout),
        Ok(o) => Err(AdapterError::WorkerFailed(o.code.unwrap_or(-1), o.stdout)),
        // Sender protocol unchanged: timeout folds to Unknown.
        Err(AdapterError::Timeout) => Err(AdapterError::Unknown),
        Err(e) => Err(e),
    }
}

/// Terminate a timed-out worker WITHOUT bypassing its restore:
/// SIGTERM the process group first (sender's armed guard restores
/// window+focus, then _exit), grace-poll up to 2s, SIGKILL only if
/// still alive. Direct SIGKILL (previous behaviour) made window/
/// focus restore impossible. Returns after reap.
fn terminate_worker(child: &mut std::process::Child, pid: u32) {
    let _ = Command::new("kill").args(["-TERM", &format!("-{pid}")]).status();
    let grace = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if std::time::Instant::now() < grace => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => break,
        }
    }
    let _ = Command::new("kill").args(["-KILL", &format!("-{pid}")]).status();
    let _ = child.kill();
    let _ = child.wait();
}
fn run_worker_split(
    bin: &PathBuf,
    bundle: &str,
    input: &str,
    timeout_secs: u64,
) -> Result<WorkerOut, AdapterError> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut child = Command::new(bin)
        .env("BRIDGE_GPT_BUNDLE_ID", bundle)
        .env(
            "PM_PAUSE_FILE",
            std::env::var("PM_PAUSE_FILE").unwrap_or_default(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| AdapterError::Unknown)?;
    let pid = child.id();
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let mut stdout = child.stdout.take().ok_or(AdapterError::Unknown)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        let _ = tx.send(buf);
    });
    // 0116: capture stderr (ax_exit12 diagnostic) so exit12 can be
    // classified busy-only vs real failure; re-emitted to the log.
    let stderr = child.stderr.take().ok_or(AdapterError::Unknown)?;
    let (etx, erx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = String::new();
        use std::io::{BufRead, BufReader};
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if press_diagnostic(&line) { eprintln!("{line}"); }
            buf.push_str(&line);
            buf.push('\n');
        }
        let _ = etx.send(buf);
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() >= deadline => {
                terminate_worker(&mut child, pid);
                // Executed worker overran its deadline: real timeout.
                return Err(AdapterError::Timeout);
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => {
                terminate_worker(&mut child, pid);
                return Err(AdapterError::Unknown);
            }
        }
    };
    // Total budget is the single deadline: recompute remaining
    // before each wait, never reuse a stale remaining for stderr.
    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
    if remaining.is_zero() { return Err(AdapterError::Timeout); }
    let text = rx.recv_timeout(remaining).map_err(|_| AdapterError::Timeout)?;
    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
    // stderr is diagnostic only: if no budget remains, drop it
    // rather than failing the worker or exceeding the deadline.
    let err_text = if remaining.is_zero() { String::new() }
        else { erx.recv_timeout(remaining).unwrap_or_default() };
    // Diagnostics already eprintln!-flushed live by stderr thread
    // (incl. timeout path); do not reprint buffer (duplicates).
    Ok(WorkerOut { stdout: text, stderr: err_text, code: status.code() })
}
/// D07 own-write proof: persisted by Runtime, re-verified on recovery.
/// Body text equality alone is never ownership.
#[derive(Debug, Clone, PartialEq)]
pub struct RecoverProof {
    pub session: String,
    pub message_id: String,
    pub fingerprint: String,
    pub reason: String,
    /// 0115A rework: credential stage贯穿落盘/重启/press/clear.
    /// write_pending needs a fresh exact readback before a first press.
    /// Only readback permits disposal. maybe_submitted is reconcile-only.
    pub stage: String,
    pub body: Option<String>,
    /// PR90 rework: REAL last pre-submit user sequence, persisted
    /// in the proof file by the sender (initial scan users, proven
    /// equal to the prepress scan users before any press). Empty =
    /// no evidence: unique-tail fallback is FORBIDDEN (no downgrade
    /// from a copied before). Never synthesized from before.
    pub pre_submit_users: Vec<String>,
}
pub fn body_fingerprint(body: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    body.len().hash(&mut h);
    body.hash(&mut h);
    format!("{:016x}", h.finish())
}
/// Sender evidence distinguishes a delayed write from exact readback
/// and a possible press. Each requires a non-empty session, exact id, and
/// (when the caller knows it) exact body fingerprint. Runtime
/// load() passes fingerprint=None (body not yet fetched); the
/// adopted fingerprint is then bound against the real body in
/// deliver_one before any press.
pub fn read_proof_file(path: &Path, message_id: &str,
                       fingerprint: Option<&str>) -> Option<RecoverProof> {
    let raw = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    // A deferred first press requires an explicit, persisted zero-press proof.
    if v["wrote"].as_bool() != Some(true) {
        return None;
    }
    // Legacy proof without stage: reconcile-only, never an
    // actionable credential (return None -> Unknown path).
    let stage = v["stage"].as_str()
        .filter(|s| matches!(*s, "readback" | "write_pending" | "maybe_submitted"))?;
    let async_write = v["async_write"].as_bool() == Some(true);
    let readback = v["readback"].as_bool();
    match stage {
        "write_pending" if async_write && readback == Some(false)
            && v["presses"].as_u64() == Some(0)
            && v["submission_not_invoked"].as_bool() == Some(true) => {}
        "readback" if readback == Some(true) && !async_write => {}
        "maybe_submitted" if readback == Some(true) || async_write => {}
        _ => return None,
    }
    let session = v["session"].as_str().filter(|s| !s.is_empty())?;
    if v["message_id"].as_str() != Some(message_id) {
        return None;
    }
    let fp = v["fingerprint"].as_str().filter(|s| !s.is_empty())?;
    if fingerprint.is_some_and(|f| f != fp) {
        return None;
    }
    let pre_submit_users = v["pre_submit_users"].as_array()?
        .iter().map(|x| x.as_str().filter(|t| !t.trim().is_empty()).map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    Some(RecoverProof {
        session: session.into(),
        message_id: message_id.into(),
        fingerprint: fp.into(),
        reason: "proof_file".into(),
        stage: stage.into(),
        pre_submit_users, body: v["body"].as_str().map(str::to_owned),
    })
}
/// 0115A r3: the ONE submit_not_taken serialization, shared by
/// sender bin and adapter tests (real receipt, never hand-filled).
/// Zero press + exact readback = readback; pressed = maybe_submitted
/// (reconcile-only, never downgraded to readback); zero press
/// without readback = unproven.
pub fn submit_not_taken_receipt(presses: usize, wrote: bool,
    session: &str, message_id: &str, body: &str) -> String {
    let stage = if presses > 0 { "maybe_submitted" }
        else if wrote { "readback" } else { "unproven" };
    serde_json::json!({"kind":"submit_not_taken","draft_intact":true,
        "fresh":true,"presses":presses,"wrote":wrote,"stage":stage,
        "session":session,"message_id":message_id,
        "fingerprint":body_fingerprint(body)}).to_string()
}
/// Latest-stage merge for one intent: maybe_submitted always wins;
/// Identity conflicts return None. A missing file on recovery
/// retains the original identity for read-only reconciliation.
pub fn merge_latest_stage(recover: Option<RecoverProof>,
    file: Option<RecoverProof>, proof_file_expected: bool)
    -> Option<RecoverProof> {
    match (recover, file) {
        (Some(mut r), Some(f)) => {
            if r.session != f.session || r.message_id != f.message_id
                || r.fingerprint != f.fingerprint {
                // Neither session can authorize a fresh echo.
                None
            } else {
                if r.stage != "maybe_submitted" { r.stage = f.stage; }
                if r.pre_submit_users.is_empty() {
                    r.pre_submit_users = f.pre_submit_users;
                } else if !f.pre_submit_users.is_empty()
                    && r.pre_submit_users != f.pre_submit_users {
                    r.pre_submit_users.clear();
                }
                Some(r)
            }
        }
        (Some(mut r), None) => {
            if proof_file_expected { r.stage = "maybe_submitted".into(); }
            Some(r)
        }
        (None, f) => f,
    }
}
/// Exit 35 is trusted only with a structured proof bound to this
/// exact message id + body fingerprint + session. Anything else
/// returns None (caller maps to Unknown, never Wait).
pub fn parse_35(out: &str, body: &str, message_id: &str) -> Option<SendOutcome> {
    let v: serde_json::Value = serde_json::from_str(out).ok()?;
    let session = v["session"].as_str().filter(|s| !s.is_empty())?;
    if v["message_id"].as_str() != Some(message_id)
        || v["fingerprint"].as_str() != Some(body_fingerprint(body).as_str()) {
        return None;
    }
    match v["kind"].as_str()? {
        "prepress_zero_press" => {
            let reason = v["reason"].as_str()?;
            if v["submission_not_invoked"].as_bool() == Some(true)
                && v["presses"].as_u64() == Some(0)
                && v["wrote"].as_bool() == Some(true)
                && v["readback"].as_bool() == Some(true)
                && v["stage"].as_str() == Some("readback")
                && matches!(reason, "prepress_timeout" | "window_changed") {
                Some(SendOutcome::Recoverable(RecoverProof {
                    session: session.into(),
                    message_id: message_id.into(),
                    fingerprint: body_fingerprint(body),
                    reason: reason.into(),
                    stage: "readback".into(), pre_submit_users: vec![], body: None,
                }))
            } else { None }
        }
        "submit_not_taken" => {
            if v["draft_intact"].as_bool() == Some(true)
                && v["fresh"].as_bool() == Some(true)
                && v["presses"].as_u64().is_some_and(|p| p <= 3) {
                // Stage must agree with presses: 0+readback is
                // provably unsubmitted; pressed is maybe_submitted
                // reconcile-only; 0+unproven is plain Wait. Any
                // other combination is untrusted (None).
                let presses = v["presses"].as_u64().unwrap_or(99);
                match (presses, v["stage"].as_str(),
                       v["wrote"].as_bool()) {
                    (0, Some("readback"), Some(true)) =>
                        Some(SendOutcome::Recoverable(RecoverProof {
                            session: session.into(),
                            message_id: message_id.into(),
                            fingerprint: body_fingerprint(body),
                            reason: "submit_not_taken".into(),
                            stage: "readback".into(), pre_submit_users: vec![], body: None,
                        })),
                    (1..=3, Some("maybe_submitted"), Some(true)) =>
                        Some(SendOutcome::Recoverable(RecoverProof {
                            session: session.into(),
                            message_id: message_id.into(),
                            fingerprint: body_fingerprint(body),
                            reason: "submit_not_taken".into(),
                            stage: "maybe_submitted".into(), pre_submit_users: vec![], body: None,
                        })),
                    (0, Some("unproven"), _) =>
                        Some(SendOutcome::Failed(
                            "submit_not_taken".into())),
                    _ => None,
                }
            } else { None }
        }
        _ => None,
    }
}
#[derive(Debug, PartialEq)]
pub enum SendOutcome {
    Delivered(String),
    Unknown(String),
    Failed(String),
    Recoverable(RecoverProof),
}
/// Parse one AX scan into (session, turns) atomically.
/// Fail-closed: absent session -> None, never confirms.
pub fn parse_snapshot(raw: &str) -> Option<(Option<String>, Vec<Turn>)> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let pick = |x: &serde_json::Value| x["session"].as_str()
        .filter(|s| !s.is_empty()).map(str::to_owned);
    let rows = v.as_array().cloned()
        .or_else(|| v["rows"].as_array().cloned())?;
    if rows.is_empty() { return None; }
    // Mixed/conflicting sessions in one scan (top-level vs row-level,
    // or row vs row): identity ambiguous, fail closed.
    let mut seen = std::collections::HashSet::new();
    if let Some(x) = pick(&v) { seen.insert(x); }
    for r in &rows { if let Some(x) = pick(r) { seen.insert(x); } }
    let session = if seen.len() == 1 { seen.into_iter().next() } else { None };
    Some((session, rows.iter().map(|r| Turn {
        role: r["role"].as_str().unwrap_or_default().into(),
        text: r["text"].as_str().unwrap_or_default().into(),
    }).collect()))
}
/// Recoverable fresh_echo: session and turns MUST come from the
/// same scan (parse_snapshot pair). Cross-session echo never ACKs.
pub fn reconcile_confirm(proof_session: &str, scan: &(Option<String>, Vec<Turn>),
                         before: &[Turn], body: &str) -> bool {
    scan.0.as_deref() == Some(proof_session)
        && confirm_delivery(before, &scan.1, body)
}
/// PR90 rework unique-tail fallback: requires REAL persisted
/// pre-submit user-sequence evidence (sender initial==prepress
/// users, stored in proof file). Missing/inconsistent evidence
/// NEVER confirms: copying before is not a second observation.
/// Evidence must be consistent with the original before (equal,
/// or unique continuous suffix either way: sliding window), the
/// retained sequence is its unique non-empty continuous suffix,
/// newest user is the exact body, exact count increases by 1
/// against the evidence. Historical same body / duplicate
/// anchor / extra user: false.
pub fn unique_tail_confirm(before: &[Turn], evidence: &[String],
                           after: &[Turn], body: &str) -> bool {
    if body.trim().is_empty() || evidence.is_empty()
        || evidence.iter().any(|x| x.trim().is_empty()) {
        return false;
    }
    fn users<'a>(rows: &'a [Turn]) -> Vec<&'a str> {
        rows.iter().filter(|r| r.role == "user")
            .map(|r| r.text.as_str()).collect()
    }
    let old = users(before);
    if old.is_empty() { return false; }
    let ev: Vec<&str> = evidence.iter().map(|x| x.as_str()).collect();
    let suffix_unique = |big: &[&str], small: &[&str]| {
        !small.is_empty() && big.ends_with(small)
            && big.windows(small.len()).filter(|w| *w == small).count() == 1
    };
    if ev != old && !suffix_unique(&old, &ev) && !suffix_unique(&ev, &old) {
        return false;
    }
    let new = users(after);
    let Some((last, retained)) = new.split_last() else { return false; };
    if !last.contains(body.trim()) || retained.is_empty()
        || !suffix_unique(&ev, retained) { return false; }
    let count = |v: &[&str]| v.iter().filter(|t| t.contains(body.trim())).count();
    count(&new) == count(&ev) + 1
}
/// Proof-bound reconcile confirm, any stage: ordinary confirm
/// first, then unique-tail when assistant/history change or a
/// sliding window broke it. A history_changed outcome alone
/// never vetoes valid delivery evidence, but the unique tail
/// still requires REAL persisted pre-submit evidence, the
/// exact body as newest user, and an exact count increase of
/// one against that evidence; missing evidence never confirms
/// on a copied before. Never used for ordinary (proof-less)
/// delivery, press, clear or nudge authorization.
pub fn reconcile_confirm_proof(proof: &RecoverProof,
    scan: &(Option<String>, Vec<Turn>), before: &[Turn], body: &str) -> bool {
    // Strict binding before any confirm/ACK: fingerprint must
    // match this exact body; session must match the scan.
    if proof.fingerprint != body_fingerprint(body)
        || proof.message_id.is_empty() || proof.session.is_empty() {
        return false;
    }
    if scan.0.as_deref() != Some(proof.session.as_str()) {
        eprintln!("reconcile rejected reason=session_mismatch");
        return false;
    }
    if confirm_delivery(before, &scan.1, body)
        || unique_tail_confirm(before, &proof.pre_submit_users, &scan.1, body) {
        return true;
    }
    let users = scan.1.iter().filter(|r| r.role == "user");
    let reason = if !users.clone().last().is_some_and(|r| r.text.contains(body.trim())) {
        "no_tail_echo"
    } else if proof.pre_submit_users.is_empty() {
        "missing_anchor"
    } else if users.clone().filter(|r| r.text.contains(body.trim())).count()
        != proof.pre_submit_users.iter().filter(|t| t.contains(body.trim())).count() + 1 {
        "echo_delta"
    } else {
        "history_or_anchor_ambiguous"
    };
    eprintln!("reconcile rejected reason={reason} before_rows={} pre_users={} observed_users={}",
        before.len(), proof.pre_submit_users.len(), users.count());
    false
}
/// Maybe-submitted reconcile ONLY (see reconcile_confirm_proof).
pub fn reconcile_confirm_maybe(proof: &RecoverProof,
    scan: &(Option<String>, Vec<Turn>), before: &[Turn], body: &str) -> bool {
    reconcile_confirm_proof(proof, scan, before, body)
}
/// PR90 rework: strict Unknown/Attempting credential binding.
/// Returns Ok(Some(session)) only when every present credential
/// field agrees with this message id + body fingerprint + the
/// proof-file credential; Ok(None) only for a fully credential-
/// less legacy intent with no proof file; Err(()) on any partial
/// or conflicting credential (caller must not confirm/ACK).
pub fn verify_reconcile_credential(
    session: Option<&str>, message_id: Option<&str>,
    fingerprint: Option<&str>, stage: Option<&str>,
    file: Option<&RecoverProof>, id: &str, body: &str)
    -> Result<Option<String>, ()> {
    let fp = body_fingerprint(body);
    if let Some(p) = file {
        if p.message_id != id || p.fingerprint != fp
            || p.session.is_empty()
            || !matches!(p.stage.as_str(), "readback" | "write_pending" | "maybe_submitted") {
            return Err(());
        }
    }
    let any = session.is_some() || message_id.is_some()
        || fingerprint.is_some() || stage.is_some();
    if !any {
        return Ok(file.map(|p| p.session.clone()));
    }
    // Partial credential is a conflict, never a downgrade.
    let (Some(s), Some(m), Some(f)) = (session, message_id, fingerprint)
        else { return Err(()); };
    if s.is_empty() || m != id || f != fp
        || stage.is_some_and(|x| !matches!(x, "readback" | "write_pending" | "maybe_submitted")) {
        return Err(());
    }
    if file.is_some_and(|p| p.session != s) { return Err(()); }
    Ok(Some(s.to_string()))
}
/// Reconcile-only scan (Busy allowed). Distinct type so it can
/// never be passed as an ordinary deliverable snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct ReconcileScan {
    pub session: String,
    pub rows: Vec<Turn>,
    pub busy: bool,
    pub minimized: Option<bool>,
}
pub fn parse_reconcile_snapshot(raw: &str) -> Option<ReconcileScan> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    if v["reconcile"].as_bool() != Some(true) { return None; }
    let session = v["session"].as_str()
        .filter(|s| !s.is_empty())?.to_string();
    let busy = v["busy"].as_bool()?;
    let (s2, rows) = parse_snapshot(raw)?;
    if s2.as_deref() != Some(session.as_str()) || rows.is_empty()
        || !rows.iter().any(|r| r.role == "user") { return None; }
    Some(ReconcileScan { session, rows, busy,
        minimized: v["minimized"].as_bool() })
}
/// 0115 disposal receipt: only the sender's verified clear
/// outcomes count; anything else is not disposal.
/// 0115 (8137181285) disposal outcome. Retry = busy/read failure/
/// foreign draft/worker error: caller retains intent+proof and
/// retries next patrol; never press, never release the head.
#[derive(Debug, PartialEq, Eq)]
pub enum ClearOutcome { Cleared, Delivered, Retry }
pub fn parse_clear_receipt(raw: &str) -> bool {
    let v: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
    v["sent"].as_bool() == Some(true)
        && matches!(v["ledger_echo_proof"].as_str(),
                    Some("cleared" | "already_clear"))
}
pub fn classify(echo: bool, strong: bool, reread: bool, proof: String) -> SendOutcome {
    // 0126: independent reread evidence confirms on its own;
    // strong native receipt confirms without reread.
    if reread || (echo && strong) {
        SendOutcome::Delivered(proof)
    } else if echo {
        SendOutcome::Unknown(proof)
    } else {
        SendOutcome::Unknown("no_echo".into())
    }
}
impl GptAdapter {
    pub fn from_env() -> Self {
        let dir = std::env::var("BRIDGE_AX_BIN_DIR").unwrap_or_default();
        Self {
            ax_bin: PathBuf::from(&dir).join("bridge-ax"),
            sender_bin: PathBuf::from(&dir).join("bridge-gpt-send"),
            bundle_id: std::env::var("BRIDGE_GPT_BUNDLE_ID")
                .unwrap_or_else(|_| "com.openai.codex".into()),
            #[cfg(test)]
            test_submissions: None,
        }
    }
    /// Exception reread: with a recover proof, session+history
    /// must come from ONE scan matching proof.session (cross-session
    /// echo never Delivered/ACK); without proof, legacy reread.
    fn reread_confirmed(&self, before: &[Turn], body: &str,
                        proof: Option<&RecoverProof>) -> bool {
        match proof {
            // Maybe-submitted: Busy read-only reconcile + unique
            // tail. Readback: ordinary first; Busy reconcile may
            // only confirm echo, never authorize press/clear.
            Some(p) if p.stage == "maybe_submitted" =>
                self.read_reconcile_snapshot()
                    .map(|sc| reconcile_confirm_maybe(p,
                        &(Some(sc.session), sc.rows), before, body))
                    .unwrap_or(false),
            // Readback (incl. history_changed proof): unique
            // tail with real evidence may confirm; the
            // history_changed reason alone is not a veto.
            // 0126: at most ONE confirmatory read (reconcile
            // snapshot: complete rows, same identity checks).
            Some(p) => self.read_reconcile_snapshot()
                .map(|sc| reconcile_confirm_proof(p,
                    &(Some(sc.session), sc.rows), before, body))
                .unwrap_or(false),
            None => self.read_session()
                .map(|a| confirm_delivery(before, &a, body))
                .unwrap_or(false),
        }
    }
    /// Single AX scan: session identity AND history from the
    /// same snapshot. fresh_echo confirmation must use this pair,
    /// never session from one read + turns from another (a session
    /// switch between reads could false-confirm and ACK).
    pub fn read_snapshot(&self) -> Result<(Option<String>, Vec<Turn>), AdapterError> {
        if self.bundle_id.split('.').count() < 2 {
            return Err(AdapterError::Unknown);
        }
        let raw = run_worker(&self.ax_bin, &self.bundle_id, "{}", 5)?;
        parse_snapshot(&raw).ok_or(AdapterError::Unknown)
    }
    /// Explicit reconcile-only read (ax.m {"reconcile":true}):
    /// pure Busy allowed, complete user rows, same 5s budget.
    /// Result is confirm-only; callers must not feed it to
    /// ordinary delivery/ready/clear/nudge gates.
    pub fn read_reconcile_snapshot(&self)
        -> Result<ReconcileScan, AdapterError> {
        if self.bundle_id.split('.').count() < 2 {
            return Err(AdapterError::Unknown);
        }
        let started = std::time::Instant::now();
        let out = run_worker(&self.ax_bin, &self.bundle_id,
                             "{\"reconcile\":true}", 5)
            .and_then(|raw| parse_reconcile_snapshot(&raw)
                .ok_or(AdapterError::Unknown));
        // No body/session text: result + window flag + duration.
        match &out {
            Ok(sc) => eprintln!("reconcile read ok busy={} minimized={:?} rows={} duration_ms={}",
                sc.busy, sc.minimized, sc.rows.len(),
                started.elapsed().as_millis()),
            Err(e) => eprintln!("reconcile read failed reason={} duration_ms={}",
                Self::read_outcome(e), started.elapsed().as_millis()),
        }
        out
    }
    pub fn read_session(&self) -> Result<Vec<Turn>, AdapterError> {
        Ok(self.read_snapshot()?.1)
    }
    /// Reader-only path: stderr captured separately for exit12
    /// classification; stdout protocol unchanged.
    pub fn read_session_classified(&self) -> Result<Vec<Turn>, ReadOutcome> {
        if self.bundle_id.split('.').count() < 2 {
            return Err(ReadOutcome::Unknown("bad_bundle".into()));
        }
        match run_worker_split(&self.ax_bin, &self.bundle_id, "{}", 5) {
            Ok(o) if o.code == Some(0) => parse_snapshot(&o.stdout)
                .map(|s| s.1)
                // Ran and exited 0 but no valid snapshot: clear
                // failure, never swallowed as unknown.
                .ok_or_else(|| ReadOutcome::Failure("parse_failed".into())),
            Ok(o) => Err(Self::classify_read(
                &AdapterError::WorkerFailed(o.code.unwrap_or(-1), o.stdout),
                &o.stderr)),
            Err(e) => Err(Self::classify_read(&e, "")),
        }
    }
    /// 0116 observation-only classification of a patrol read result:
    /// "busy" only when exit12's diagnostic reasons are exactly
    /// ["busy"]; every other failure carries its real reason code.
    /// Never treats composite exit12 as Busy by default.
    pub fn classify_read(err: &AdapterError, stderr: &str) -> ReadOutcome {
        match err {
            AdapterError::Busy => ReadOutcome::Busy,
            AdapterError::WorkerFailed(12, _) => {
                let reasons = stderr
                    .lines()
                    .find_map(|l| l.strip_prefix("ax_exit12 "))
                    .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                    .and_then(|v| {
                        v["reasons"].as_array().map(|a| {
                            a.iter()
                                .filter_map(|r| r.as_str().map(str::to_string))
                                .collect::<Vec<_>>()
                        })
                    });
                match reasons.as_deref() {
                    // Pure busy with complete evidence only.
                    Some([r]) if r == "busy" => ReadOutcome::Busy,
                    Some(rs) if !rs.is_empty()
                        && rs.iter().all(|r| r != "busy") =>
                        ReadOutcome::Failure(rs.join("_")),
                    // Composite incl. busy, or missing/garbled
                    // diagnostic: unknown, never a real failure.
                    _ => ReadOutcome::Unknown("exit12_unknown".into()),
                }
            }
            AdapterError::WorkerFailed(code, _) => match code {
                10 => ReadOutcome::Failure("ax_unauthorized".into()),
                11 => ReadOutcome::Failure("no_window".into()),
                13 => ReadOutcome::Failure("rows_empty".into()),
                17 => ReadOutcome::Failure("invalid_request".into()),
                18 => ReadOutcome::Failure("no_app".into()),
                19 => ReadOutcome::Failure("app_not_unique".into()),
                23 => ReadOutcome::Failure("window_changed".into()),
                // Executed worker exited nonzero: clear failure.
                c => ReadOutcome::Failure(format!("worker_failed_{c}")),
            },
            // Executed read exceeded deadline: one real failure.
            // Later pending cycles do not re-count (runtime).
            AdapterError::Timeout =>
                ReadOutcome::Failure("read_timeout".into()),
            AdapterError::Unknown => ReadOutcome::Unknown("read_unknown".into()),
            other => ReadOutcome::Unknown(
                format!("{other}").replace(' ', "_")),
        }
    }
    pub fn read_outcome(err: &AdapterError) -> String {
        match Self::classify_read(err, "") {
            ReadOutcome::Busy => "busy".into(),
            ReadOutcome::Failure(r) => r,
            ReadOutcome::Unknown(r) => r,
        }
    }
    /// before is the persisted intent snapshot from Runtime; a
    /// historical same body neither blocks a legal new send nor
    /// proves delivery (confirm_delivery counts the increase).
    pub fn send(&self, body: &str, before: &[Turn]) -> SendOutcome {
        self.send_recover(body, before, "", None)
    }
    pub fn send_recover(&self, body: &str, before: &[Turn], message_id: &str,
                        recover_proof: Option<&RecoverProof>) -> SendOutcome {
        self.send_recover_proof(body, before, message_id, recover_proof, None)
    }
    /// 0115 (8137092198) exhausted-retry disposal: ask the sender to clear a
    /// proof-bound own draft (fresh exact-draft/history/echo
    /// evidence inside the sender; foreign draft untouched).
    /// Cleared only on verified cleared/already_clear receipt
    /// with no delivery reread; Delivered if the reread confirms
    /// fresh echo; every failure (busy Err12, scan/read failure,
    /// foreign draft, bad receipt, worker error) is Retry.
    pub fn clear_own_draft(&self, body: &str, before: &[Turn],
                           message_id: &str, proof: &RecoverProof)
                           -> ClearOutcome {
        let req = serde_json::json!({"send": body, "message_id": message_id,
            "clear_own_draft": true,
            "recover_proof": {"session": proof.session,
                "message_id": proof.message_id,
                "fingerprint": proof.fingerprint, "stage": proof.stage, "pre_submit_users": proof.pre_submit_users},
            "before": before.iter().map(|t| serde_json::json!(
                {"role": t.role, "text": t.text})).collect::<Vec<_>>()});
        match run_worker(&self.sender_bin, &self.bundle_id, &req.to_string(), 30) {
            Ok(raw) if parse_clear_receipt(&raw) => {
                if self.reread_confirmed(before, body, Some(proof)) {
                    ClearOutcome::Delivered
                } else {
                    ClearOutcome::Cleared
                }
            }
            _ => ClearOutcome::Retry,
        }
    }
    /// 0115 variant: proof_file is where the sender persists
    /// ownership proof after write+readback, before press. On
    /// Unknown outcomes (16 / unproven 35 / worker uncertain) after
    /// a reread that does not confirm delivery, a valid proof file
    /// converts the outcome to Recoverable, never blind Parked.
    pub fn send_recover_proof(&self, body: &str, before: &[Turn],
                              message_id: &str,
                              recover_proof: Option<&RecoverProof>,
                              proof_file: Option<&Path>) -> SendOutcome {
        #[cfg(test)]
        if let Some(record) = &self.test_submissions {
            record.lock().unwrap().push(body.to_string());
            return SendOutcome::Delivered("test_double".into());
        }
        let req = serde_json::json!({"send": body, "message_id": message_id,
            "proof_file": proof_file.map(|p| p.to_string_lossy().into_owned()),
            "recover_proof": recover_proof.map(|p| serde_json::json!({
                "session": p.session, "message_id": p.message_id,
                "fingerprint": p.fingerprint, "stage": p.stage, "pre_submit_users": p.pre_submit_users})), "before": before.iter().map(|t| serde_json::json!({"role": t.role, "text": t.text})).collect::<Vec<_>>()});
        let proof_recoverable = || proof_file.and_then(|p|
            read_proof_file(p, message_id, Some(&body_fingerprint(body))));
        // 8137241898: bind proof session BEFORE any fresh_echo
        // confirmation. A normal send has recover_proof=None, but
        // the sender may have persisted proof (session+id+fp)
        // during the worker run; reread must reconcile only in
        // that session, never sessionless patrol/history confirm.
        // Latest persisted stage wins online too: a recovery
        // press writes maybe_submitted to the proof file before
        // pressing; the stale in-memory readback must never
        // downgrade it on timeout/uncertain outcomes.
        // history_changed proof-write failure must not reuse a
        // stale credential from an earlier attempt.
        if recover_proof.is_none() {
            if let Some(existing) = proof_recoverable() {
                return SendOutcome::Recoverable(existing);
            }
            if let Some(p) = proof_file { let existed=p.exists(); let removed=std::fs::remove_file(p).is_ok(); eprintln!("proof_delete reason=pre_send_stale existed={existed} removed={removed} message_id={message_id}"); }
        }
        let worker = run_worker(&self.sender_bin, &self.bundle_id, &req.to_string(), 30);
        let file = proof_recoverable();
        let bound = merge_latest_stage(
            recover_proof.cloned(), file.clone(),
            proof_file.is_some() && recover_proof.is_some());
        // Never fall through to a sessionless reread on conflict,
        // including a strong receipt or an uncertain worker exit.
        if (recover_proof.is_some() && bound.is_none())
            || (file.is_none() && proof_file.is_some_and(|p| p.try_exists().unwrap_or(true))) {
            return SendOutcome::Unknown("credential_conflict".into());
        }
        match worker {
            Ok(raw) => {
                let receipt: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
                let proof = receipt["ledger_echo_proof"]
                    .as_str()
                    .unwrap_or("none")
                    .to_string();
                let strong = receipt["ledger_fresh_echo"].as_bool() == Some(true)
                    && matches!(proof.as_str(), "full_history" | "unique_user_tail");
                let echo = receipt["sent"].as_bool() == Some(true)
                    && receipt["echo_confirmed"].as_bool() == Some(true);
                // R01: trusted only sent+echo+strong -> 0 reads.
                // Reread confirm requires valid session binding.
                let reread = !(echo && strong) && bound.is_some()
                    && self.reread_confirmed(before, body, bound.as_ref());
                let outcome = classify(echo, strong, reread,
                    if reread { "reread".into() } else { proof });
                // 0115 runtime proof recovery: weak/no-echo receipt
                // Unknown with a valid sender proof file and no
                // reread confirmation -> Recoverable in-process,
                // never Parked awaiting restart.
                match outcome {
                    SendOutcome::Unknown(_) if !reread => {
                        match file {
                            Some(p) => SendOutcome::Recoverable(p),
                            None => outcome,
                        }
                    }
                    other => other,
                }
            }
            Err(AdapterError::WorkerFailed(35, out)) => {
                // No trusted proof -> Unknown (reconcile only), never Wait.
                parse_35(&out, body, message_id).unwrap_or_else(|| {
                    if self.reread_confirmed(before, body, bound.as_ref()) {
                        SendOutcome::Delivered("reread".into())
                    } else if let Some(proof) = bound {
                        SendOutcome::Recoverable(proof)
                    } else {
                        SendOutcome::Unknown("unproven_35".into())
                    }
                })
            }
            Err(AdapterError::WorkerFailed(34, out)) => {
                // 0115A §3.12A2: structured draft_blocked reason,
                // whitelisted; undivided legacy 34 = unknown.
                let v: serde_json::Value =
                    serde_json::from_str(&out).unwrap_or_default();
                let reason = match v["reason"].as_str() {
                    Some(s @ ("proof_mismatch" | "foreign_draft"
                        | "window_changed" | "echo_suspected"
                        | "draft_empty" | "unreadable")) => s,
                    _ => "unknown",
                };
                SendOutcome::Failed(match v["draft_fingerprint"].as_str() { Some(fp) => format!("prewrite_code=34:{reason}:{fp}"), None => format!("prewrite_code=34:{reason}") })
            }
            Err(AdapterError::WorkerFailed(code, _))
                if matches!(code, 12 | 17 | 30 | 31 | 32 | 33) =>
            {
                SendOutcome::Failed(format!("prewrite_code={code}"))
            }
            Err(e) => {
                if self.reread_confirmed(before, body, bound.as_ref()) {
                    SendOutcome::Delivered("reread".into())
                } else if let Some(proof) = bound {
                    // 16 / worker uncertain + valid proof file.
                    SendOutcome::Recoverable(proof)
                } else {
                    if let AdapterError::WorkerFailed(16, out) = e {
                        let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
                        let reason = match v["postwrite_check"].as_str() {
                            Some(s @ ("input_failed" | "pause_lost" | "prepress_timeout" | "history_changed" | "readback_mismatch" | "window_changed" | "echo_missing" | "press_uncertain")) => s,
                            _ => "postwrite_uncertain",
                        };
                        SendOutcome::Unknown(reason.into())
                    } else if proof_file.is_some_and(|p| matches!(p.try_exists(), Ok(false))) {
                        // R03: AXValue is always preceded by a
                        // persisted write_pending proof, so an
                        // absent proof proves zero write this
                        // attempt (timeout in restore/scan):
                        // safe Wait retry, never Parked.
                        eprintln!("proof_absent_zero_write message_id={message_id}");
                        SendOutcome::Failed("prewrite_code=32".into())
                    } else {
                        SendOutcome::Unknown("worker_uncertain".into())
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminate_worker_terms_before_kill() {
        use std::os::unix::process::CommandExt;
        let mut child = Command::new("/bin/sh")
            .args(["-c", "trap 'exit 143' TERM; while true; do sleep 0.05; done"])
            .process_group(0).spawn().unwrap();
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let t = std::time::Instant::now();
        terminate_worker(&mut child, pid);
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }
    #[test]
    fn async_maybe_proof_parse() {
        let dir = std::env::temp_dir();
        let mk = |name: &str, body: String| {
            let p = dir.join(format!("bridge2-async-{}-{name}", std::process::id()));
            std::fs::write(&p, body).unwrap(); p };
        let fp = body_fingerprint("msg");
        let ok = mk("ok", format!(r#"{{"session":"s","message_id":"gpt:9","fingerprint":"{fp}","stage":"maybe_submitted","pre_submit_users":["hi"],"wrote":true,"readback":false,"async_write":true}}"#));
        let p = read_proof_file(&ok, "gpt:9", Some(&fp)).unwrap();
        assert_eq!(p.stage, "maybe_submitted");
        let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&ok).unwrap()).unwrap();
        v["stage"] = "write_pending".into();
        for (presses, not_invoked, accepted) in [(0,false,false), (1,true,false), (0,true,true)] {
            v["presses"] = presses.into();
            v["submission_not_invoked"] = not_invoked.into();
            std::fs::write(&ok, v.to_string()).unwrap();
            assert_eq!(read_proof_file(&ok, "gpt:9", Some(&fp)).is_some(), accepted);
        }
        let pending = read_proof_file(&ok, "gpt:9", Some(&fp)).unwrap();
        assert_eq!(merge_latest_stage(Some(p.clone()), Some(pending.clone()), true).unwrap().stage, "maybe_submitted");
        assert_eq!(merge_latest_stage(Some(pending), Some(p), true).unwrap().stage, "maybe_submitted");
        // readback stage without exact readback: rejected.
        let bad = mk("bad", format!(r#"{{"session":"s","message_id":"gpt:9","fingerprint":"{fp}","stage":"readback","pre_submit_users":["hi"],"wrote":true,"readback":false,"async_write":true}}"#));
        assert!(read_proof_file(&bad, "gpt:9", Some(&fp)).is_none());
        // maybe without async_write: rejected.
        let bad2 = mk("bad2", format!(r#"{{"session":"s","message_id":"gpt:9","fingerprint":"{fp}","stage":"maybe_submitted","pre_submit_users":["hi"],"wrote":true,"readback":false}}"#));
        assert!(read_proof_file(&bad2, "gpt:9", Some(&fp)).is_none());
        for p in [ok, bad, bad2] { let _ = std::fs::remove_file(p); }
    }
    #[test]
    fn worker_stderr_never_pollutes_sender_stdout() {
        let line = "sender press minimized=Some(true) press_no=1 message_id=gpt:7";
        assert!(press_diagnostic(line));
        assert!(press_diagnostic("sender async_maybe stage=write_pending message_id=gpt:7"));
        assert!(press_diagnostic("sender prepress_scan code=12 message_id=gpt:7"));
        assert!(!press_diagnostic(&format!("{line} extra")));
        // PR91 new formats + nudge id accepted, body rejected.
        assert!(press_diagnostic("sender press press_no=1 message_id=gpt:7 button_label=Some(\"Send\") draft_before=exact"));
        // Intent (pre-press, may still abort) vs result (actual).
        assert!(press_diagnostic("sender press_intent press_no=1 message_id=gpt:7 button_label=Some(\"Send\") draft_before=exact history_changed=false"));
        assert!(press_diagnostic("sender press_result code=0 press_no=1 message_id=nudge:gpt:7"));
        assert!(press_diagnostic("sender postpress draft_after=empty echo=0 press_no=1 message_id=gpt:7"));
        assert!(!press_diagnostic("sender press hello message_id=gpt:7"));
        // Force-restore / refuse / restore logs must not be filtered.
        assert!(press_diagnostic("sender refuse reason=busy code=1 stage=initial_scan message_id=gpt:7"));
        assert!(press_diagnostic("sender force_restore_ok message_id=gpt:7"));
        assert!(press_diagnostic("sender force_restore_failed code=24 message_id=gpt:7"));
        assert!(press_diagnostic("sender restore_state_done message_id=gpt:7"));
        assert!(press_diagnostic("sender force_restore unminimize=0 raise=0 activate=1 was_minimized=1 was_visible=0 notes=3"));
        assert!(press_diagnostic("sender force_restore_rollback why=unminimize_failed reminimize=0"));
        assert!(press_diagnostic("sender restore_state rc=0"));
        assert!(!press_diagnostic("sender force_restore hello"));
        assert!(!press_diagnostic("sender refuse reason=busy"));
        assert!(press_diagnostic("sender proof_mismatch reason=identity_mismatch session_ok=false message_id=gpt:7"));
        assert!(press_diagnostic("sender proof_mismatch reason=draft_mismatch message_id=batch:gpt:1"));
        assert!(!press_diagnostic("sender proof_mismatch reason=x message_id=evil:1"));
        // exit35/exit16 with non-empty stderr: stdout JSON intact.
        for code in [35, 16] {
            let path = std::env::temp_dir().join(format!(
                "bridge2-worker-{}-{code}.sh", std::process::id()));
            std::fs::write(&path, format!(
                "#!/bin/sh\necho '{{\"kind\":\"x\"}}'\necho diag >&2\necho '{line}' >&2\nexit {code}\n")).unwrap();
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path,
                    std::fs::Permissions::from_mode(0o755)).unwrap(); }
            match run_worker(&path, "com.example.app", "{}", 5) {
                Err(AdapterError::WorkerFailed(c, out)) => {
                    assert_eq!(c, code);
                    assert!(serde_json::from_str::<serde_json::Value>(
                        out.trim()).is_ok(), "stdout polluted: {out}");
                    assert!(!out.contains("diag"));
                }
                other => panic!("unexpected {other:?}"),
            }
            let _ = std::fs::remove_file(&path);
        }
        // Real worker timeout stays within budget (+kill slack).
        let path = std::env::temp_dir().join(format!(
            "bridge2-worker-{}-slow.sh", std::process::id()));
        std::fs::write(&path, "#!/bin/sh\nsleep 5\n").unwrap();
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path,
                std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let t = std::time::Instant::now();
        assert_eq!(run_worker(&path, "com.example.app", "{}", 1),
                   Err(AdapterError::Unknown));
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn read_classification_busy_failure_unknown() {
        let e12 = AdapterError::WorkerFailed(12, String::new());
        let diag = |rs: &str| format!(
            "ax_exit12 {{\"reasons\":[{rs}]}}\n");
        assert_eq!(GptAdapter::classify_read(&e12, &diag("\"busy\"")),
                   ReadOutcome::Busy);
        assert_eq!(GptAdapter::classify_read(&e12, &diag("\"broken\"")),
                   ReadOutcome::Failure("broken".into()));
        // Composite incl. busy / missing / garbled: unknown.
        assert!(matches!(GptAdapter::classify_read(
            &e12, &diag("\"busy\",\"broken\"")), ReadOutcome::Unknown(_)));
        assert!(matches!(GptAdapter::classify_read(&e12, ""),
                   ReadOutcome::Unknown(_)));
        assert!(matches!(GptAdapter::classify_read(&e12, "garbage"),
                   ReadOutcome::Unknown(_)));
        assert!(matches!(GptAdapter::classify_read(
            &AdapterError::Unknown, ""), ReadOutcome::Unknown(_)));
        assert_eq!(GptAdapter::classify_read(
            &AdapterError::WorkerFailed(11, String::new()), ""),
            ReadOutcome::Failure("no_window".into()));
        // Executed-read timeout is one real failure; unlisted
        // nonzero worker exit is a clear failure too.
        assert_eq!(GptAdapter::classify_read(
            &AdapterError::Timeout, ""),
            ReadOutcome::Failure("read_timeout".into()));
        assert_eq!(GptAdapter::classify_read(
            &AdapterError::WorkerFailed(99, String::new()), ""),
            ReadOutcome::Failure("worker_failed_99".into()));
        // Exit 0 with no valid snapshot: parse failure, not unknown.
        let path = std::env::temp_dir().join(format!(
            "bridge2-reader-{}-garbage.sh", std::process::id()));
        std::fs::write(&path, "#!/bin/sh\necho garbage\n").unwrap();
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path,
                std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let ad = GptAdapter { ax_bin: path.clone(),
            sender_bin: path.clone(), bundle_id: "com.example.app".into(), test_submissions: None };
        assert_eq!(ad.read_session_classified(),
            Err(ReadOutcome::Failure("parse_failed".into())));
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn frames() {
        assert_eq!(
            parse_frames("BRIDGE-BEGIN-MUSE\nhi\nBRIDGE-END-MUSE", "MUSE"),
            vec!["hi"]
        );
        assert!(parse_frames("BRIDGE-BEGIN-GPT\nhi\nBRIDGE-END-GPT", "MUSE").is_empty());
    }
    #[test]
    fn send_checks() {
        assert!(check_send(AdapterState::Busy, "", "x", "x").is_ok());
        assert_eq!(check_send(AdapterState::Busy, "edited", "x", "x"),
                   Err(AdapterError::DraftNotEmpty));
        assert_eq!(check_send(AdapterState::Busy, "", "y", "x"),
                   Err(AdapterError::ReadbackMismatch));
        assert_eq!(check_send(AdapterState::Unknown, "", "x", "x"),
                   Err(AdapterError::Unknown));
        assert!(check_send(AdapterState::Idle, "", "x", "x").is_ok());
    }
    #[test]
    fn tri_state() {
        assert_eq!(
            classify(true, true, false, "full_history".into()),
            SendOutcome::Delivered("full_history".into())
        );
        assert_eq!(
            classify(true, false, false, "weak_native".into()),
            SendOutcome::Unknown("weak_native".into())
        );
        assert_eq!(
            classify(true, false, true, "weak_native".into()),
            SendOutcome::Delivered("weak_native".into())
        );
        // 0126: reread evidence alone confirms; no evidence no.
        assert_eq!(classify(false, false, true, "r".into()),
            SendOutcome::Delivered("r".into()));
        assert_eq!(classify(false, true, false, "r".into()),
            SendOutcome::Unknown("no_echo".into()));
    }
    #[test]
    fn t0126_read_counts() {
        // Fake sender/ax counting ax reads via marker file.
        let dir = std::env::temp_dir();
        let run = |tag: &str, receipt: &str, session: &str| {
            let cnt = dir.join(format!("b126-{tag}-{}.cnt", std::process::id()));
            let sender = dir.join(format!("b126-{tag}-s-{}.sh", std::process::id()));
            let ax = dir.join(format!("b126-{tag}-a-{}.sh", std::process::id()));
            std::fs::write(&sender, format!("#!/bin/sh\ncat >/dev/null\necho '{receipt}'\n")).unwrap();
            std::fs::write(&ax, format!("#!/bin/sh\ncat >/dev/null\necho x >> {}\necho '{{\"reconcile\":true,\"session\":\"{session}\",\"busy\":false,\"rows\":[{{\"role\":\"assistant\",\"text\":\"ready\"}},{{\"role\":\"user\",\"text\":\"msg\"}}]}}'\n", cnt.display())).unwrap();
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt;
                for f in [&sender, &ax] { std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap(); } }
            let ad = GptAdapter { ax_bin: ax.clone(), sender_bin: sender.clone(),
                bundle_id: "com.example.app".into(), test_submissions: None };
            let before = vec![Turn{role:"assistant".into(),text:"ready".into()}];
            let proof = RecoverProof { session: "s".into(), message_id: "gpt:126".into(),
                fingerprint: body_fingerprint("msg"), reason: String::new(),
                stage: "readback".into(), body: Some("msg".into()), pre_submit_users: vec![] };
            let pf = dir.join(format!("b126-{tag}-{}.proof", std::process::id()));
            std::fs::write(&pf, serde_json::json!({"wrote":true,"stage":"readback","readback":true,"session":"s","message_id":"gpt:126","fingerprint":body_fingerprint("msg"),"body":"msg","pre_submit_users":[]}).to_string()).unwrap();
            let out = ad.send_recover_proof("msg", &before, "gpt:126", Some(&proof), Some(&pf));
            let _ = std::fs::remove_file(&pf);
            let reads = std::fs::read_to_string(&cnt).map(|s| s.lines().count()).unwrap_or(0);
            for f in [&sender,&ax,&cnt] { let _ = std::fs::remove_file(f); }
            (out, reads)
        };
        let strong = r#"{"sent":true,"echo_confirmed":true,"ledger_fresh_echo":true,"ledger_echo_proof":"full_history"}"#;
        assert_eq!(run("strong", strong, "s"), (SendOutcome::Delivered("full_history".into()), 0));
        let weak = r#"{"sent":true,"echo_confirmed":false,"ledger_echo_proof":"weak"}"#;
        assert_eq!(run("weak", weak, "s"), (SendOutcome::Delivered("reread".into()), 1));
        assert_ne!(run("wrong", weak, "other").0, SendOutcome::Delivered("reread".into()));
        // Wrong session: proof-bound reread must not confirm.
        let proof = RecoverProof { session: "s".into(), message_id: "gpt:126".into(),
            fingerprint: body_fingerprint("msg"), reason: String::new(),
            stage: "readback".into(), body: Some("msg".into()),
            pre_submit_users: vec![] };
        assert!(!reconcile_confirm_proof(&proof,
            &(Some("other".into()), vec![Turn{role:"assistant".into(),text:"ready".into()},Turn{role:"user".into(),text:"msg".into()}]),
            &[Turn{role:"assistant".into(),text:"ready".into()}], "msg"));
    }
    #[test]
    fn parse_35_requires_trusted_proof() {
        let fp = body_fingerprint("msg");
        let ok = format!(r#"{{"kind":"prepress_zero_press","submission_not_invoked":true,"presses":0,"wrote":true,"readback":true,"stage":"readback","reason":"prepress_timeout","session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(matches!(parse_35(&ok, "msg", "gpt:7"),
            Some(SendOutcome::Recoverable(_))));
        // Same text, wrong message id / fingerprint / no proof: untrusted.
        assert!(parse_35(&ok, "msg", "gpt:8").is_none());
        // wrote+zero_press without readback stage: no upgrade.
        let wrote_only = format!(r#"{{"kind":"prepress_zero_press","submission_not_invoked":true,"presses":0,"wrote":true,"reason":"prepress_timeout","session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(parse_35(&wrote_only, "msg", "gpt:7").is_none());
        assert!(parse_35(&ok, "other", "gpt:7").is_none());
        assert!(parse_35(r#"{"postwrite_check":"submit_not_taken","presses":0}"#,
            "msg", "gpt:7").is_none());
        // Real sender serialization, both paths: zero press keeps
        // readback recovery; pressed is maybe_submitted only.
        let zero = submit_not_taken_receipt(0, true, "s", "gpt:7", "msg");
        assert!(matches!(parse_35(&zero, "msg", "gpt:7"),
            Some(SendOutcome::Recoverable(p)) if p.stage == "readback"));
        let taken = submit_not_taken_receipt(1, true, "s", "gpt:7", "msg");
        assert!(matches!(parse_35(&taken, "msg", "gpt:7"),
            Some(SendOutcome::Recoverable(p))
                if p.stage == "maybe_submitted"));
        let unproven = submit_not_taken_receipt(0, false, "s", "gpt:7", "msg");
        assert_eq!(parse_35(&unproven, "msg", "gpt:7"),
            Some(SendOutcome::Failed("submit_not_taken".into())));
        // Pressed receipt relabelled readback / stage-less: untrusted.
        let relabelled = taken.replace("maybe_submitted", "readback");
        assert!(parse_35(&relabelled, "msg", "gpt:7").is_none());
        let stageless = format!(r#"{{"kind":"submit_not_taken","draft_intact":true,"fresh":true,"presses":0,"wrote":true,"session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(parse_35(&stageless, "msg", "gpt:7").is_none());
        // Latest-stage merge: file maybe_submitted beats stale
        // readback; missing file on recovery downgrades.
        let rec = RecoverProof { session: "s".into(), body: None,
            message_id: "gpt:7".into(), fingerprint: fp.clone(),
            reason: "r".into(), stage: "readback".into(), pre_submit_users: vec!["a".into()] };
        let mut other = rec.clone();
        other.session = "other".into();
        let merged = merge_latest_stage(Some(rec.clone()), Some(other), true);
        let user = |s: &str| Turn { role: "user".into(), text: s.into() };
        let foreign = (Some("other".into()), vec![user("a"), user("msg")]);
        assert_eq!(rec.fingerprint, body_fingerprint("msg"));
        assert!(!merged.as_ref().is_some_and(|p|
            reconcile_confirm_maybe(p, &foreign, &[user("a")], "msg")));
        assert!(merged.is_none());
        let mut file = rec.clone(); file.stage = "maybe_submitted".into();
        assert_eq!(merge_latest_stage(Some(rec.clone()), Some(file), true)
            .unwrap().stage, "maybe_submitted");
        assert_eq!(merge_latest_stage(Some(rec.clone()), None, true)
            .unwrap().stage, "maybe_submitted");
        assert_eq!(merge_latest_stage(Some(rec), None, false)
            .unwrap().stage, "readback");
        // 8137241898: draft_intact_unknown kind removed; even a
        // fresh-marked intact observation is untrusted. Ownership
        // comes only from the persisted proof file.
        let intact = format!(r#"{{"kind":"draft_intact_unknown","draft_intact":true,"fresh":true,"presses":1,"wrote":true,"session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(parse_35(&intact, "msg", "gpt:7").is_none());
        let stale = format!(r#"{{"kind":"draft_intact_unknown","draft_intact":true,"fresh":false,"presses":1,"wrote":true,"session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(parse_35(&stale, "msg", "gpt:7").is_none());
        assert!(parse_35(&intact, "msg", "gpt:8").is_none());
        let intact_zero = format!(r#"{{"kind":"draft_intact_unknown","draft_intact":true,"fresh":true,"presses":0,"wrote":true,"session":"s","message_id":"gpt:7","fingerprint":"{fp}"}}"#);
        assert!(parse_35(&intact_zero, "msg", "gpt:7").is_none());
    }
    #[test]
    fn clear_receipt_validation() {
        assert!(parse_clear_receipt(
            r#"{"sent":true,"ledger_echo_proof":"cleared"}"#));
        assert!(parse_clear_receipt(
            r#"{"sent":true,"ledger_echo_proof":"already_clear"}"#));
        assert!(!parse_clear_receipt(
            r#"{"sent":true,"ledger_echo_proof":"full_history"}"#));
        assert!(!parse_clear_receipt(r#"{"sent":false}"#));
        assert!(!parse_clear_receipt("garbage"));
    }
    #[test]
    fn proof_file_validation() {
        let fp = body_fingerprint("msg");
        let path = std::env::temp_dir().join(format!(
            "bridge2-proof-{}-adapter.json", std::process::id()));
        let write = |session: &str, wrote: bool, readback: bool| {
            std::fs::write(&path, format!(
                r#"{{"session":"{session}","message_id":"gpt:7","fingerprint":"{fp}","wrote":{wrote},"readback":{readback},"stage":"readback","pre_submit_users":[]}}"#)
            ).unwrap();
        };
        write("s", true, true);
        let proof = read_proof_file(&path, "gpt:7", Some(&fp)).unwrap();
        assert_eq!((proof.session.as_str(), proof.message_id.as_str(),
                    proof.fingerprint.as_str()), ("s", "gpt:7", fp.as_str()));
        // Fingerprint unknown at runtime load: adopted, bound later.
        assert!(read_proof_file(&path, "gpt:7", None).is_some());
        // Exact id + fingerprint binding.
        assert!(read_proof_file(&path, "gpt:8", Some(&fp)).is_none());
        assert!(read_proof_file(&path, "gpt:7",
            Some(&body_fingerprint("other"))).is_none());
        // wrote/readback/session are all required.
        write("s", false, true);
        assert!(read_proof_file(&path, "gpt:7", Some(&fp)).is_none());
        write("s", true, false);
        assert!(read_proof_file(&path, "gpt:7", Some(&fp)).is_none());
        write("", true, true);
        assert!(read_proof_file(&path, "gpt:7", Some(&fp)).is_none());
        let _ = std::fs::remove_file(&path);
        assert!(read_proof_file(&path, "gpt:7", Some(&fp)).is_none());
    }
    #[test]
    fn same_scan_session_and_history_no_cross_session_ack() {
        let before = vec![Turn{role:"user".into(),text:"hi".into()}];
        // Echo present but in a DIFFERENT session: no confirm/ACK.
        let other = parse_snapshot(r#"[{"session":"other","role":"user","text":"hi"},{"session":"other","role":"user","text":"msg"}]"#).unwrap();
        assert!(!reconcile_confirm("s", &other, &before, "msg"));
        // Same session, same scan: confirms.
        let same = parse_snapshot(r#"[{"session":"s","role":"user","text":"hi"},{"session":"s","role":"user","text":"msg"}]"#).unwrap();
        assert!(reconcile_confirm("s", &same, &before, "msg"));
        // Object form, session+rows together.
        let obj = parse_snapshot(r#"{"session":"s","rows":[{"role":"user","text":"hi"},{"role":"user","text":"msg"}]}"#).unwrap();
        assert!(reconcile_confirm("s", &obj, &before, "msg"));
        // No session / mixed sessions / garbage: fail closed.
        // Reader cli_read contract: {"session":..,"rows":[..]} (ax.m).
        // Empty session (title unreadable) stays fail-closed None.
        let empty = parse_snapshot(r#"{"session":"","rows":[{"role":"user","text":"hi"}]}"#).unwrap();
        assert_eq!(empty.0, None);
        assert_eq!(empty.1.len(), 1);
        let none = parse_snapshot(r#"[{"role":"user","text":"hi"},{"role":"user","text":"msg"}]"#).unwrap();
        assert!(!reconcile_confirm("s", &none, &before, "msg"));
        let mixed = parse_snapshot(r#"[{"session":"s","role":"user","text":"hi"},{"session":"x","role":"user","text":"msg"}]"#).unwrap();
        assert!(!reconcile_confirm("s", &mixed, &before, "msg"));
        // Top-level vs row-level session conflict: fail closed either way.
        let conflict = parse_snapshot(r#"{"session":"s","rows":[{"session":"x","role":"user","text":"hi"},{"session":"x","role":"user","text":"msg"}]}"#).unwrap();
        assert_eq!(conflict.0, None);
        assert!(!reconcile_confirm("s", &conflict, &before, "msg"));
        assert!(!reconcile_confirm("x", &conflict, &before, "msg"));
        // Top-level agreeing with row-level still confirms.
        let agree = parse_snapshot(r#"{"session":"s","rows":[{"session":"s","role":"user","text":"hi"},{"session":"s","role":"user","text":"msg"}]}"#).unwrap();
        assert!(reconcile_confirm("s", &agree, &before, "msg"));
        assert!(parse_snapshot("not json").is_none());
        assert!(parse_snapshot("[]").is_none());
    }
    #[test]
    fn busy_reconcile_unique_tail_and_parse() {
        let t = |r: &str, x: &str| Turn { role: r.into(), text: x.into() };
        let before = vec![t("user","a"), t("assistant","r1"),
                          t("user","b"), t("assistant","r2")];
        let after = vec![t("user","b"), t("assistant","rX"),
                         t("user","msg")];
        let ev = vec!["a".to_string(), "b".to_string()];
        let proof = RecoverProof { session: "s".into(), body: None,
            message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), reason: "r".into(),
            stage: "maybe_submitted".into(),
            pre_submit_users: ev.clone() };
        assert!(unique_tail_confirm(&before, &ev, &after, "msg"));
        assert!(reconcile_confirm_maybe(&proof,
            &(Some("s".into()), after.clone()), &before, "msg"));
        // Missing evidence: NO downgrade confirm, even though
        // before alone would have matched (copied-before trap).
        assert!(!unique_tail_confirm(&before, &[], &after, "msg"));
        let mut noev = proof.clone(); noev.pre_submit_users.clear();
        assert!(!reconcile_confirm_maybe(&noev,
            &(Some("s".into()), after.clone()), &before, "msg"));
        // Inconsistent evidence / wrong fingerprint / wrong session.
        assert!(!unique_tail_confirm(&before,
            &["x".to_string(), "b".to_string()], &after, "msg"));
        let mut badfp = proof.clone();
        badfp.fingerprint = body_fingerprint("other");
        assert!(!reconcile_confirm_maybe(&badfp,
            &(Some("s".into()), after.clone()), &before, "msg"));
        assert!(!reconcile_confirm_maybe(&proof,
            &(Some("x".into()), after.clone()), &before, "msg"));
        // No echo / duplicate anchor / extra user.
        assert!(!unique_tail_confirm(&before, &ev, &before, "msg"));
        let dup = vec![t("user","b"), t("user","b")];
        assert!(!unique_tail_confirm(&dup,
            &["b".to_string(), "b".to_string()],
            &[t("user","b"), t("user","msg")], "msg"));
        assert!(!unique_tail_confirm(&before, &ev,
            &[t("user","b"), t("user","other"), t("user","msg")], "msg"));
        // Historical same body without increase vs evidence.
        let hist = vec![t("user","msg"), t("user","b")];
        assert!(!unique_tail_confirm(&hist,
            &["msg".to_string(), "b".to_string()],
            &[t("user","b"), t("user","msg")], "msg"));
        // Strict credential binding: partial/conflict = Err.
        let fp = body_fingerprint("msg");
        assert_eq!(verify_reconcile_credential(None, None, None, None,
            None, "gpt:7", "msg"), Ok(None));
        assert_eq!(verify_reconcile_credential(Some("s"),
            Some("gpt:7"), Some(&fp), Some("maybe_submitted"),
            Some(&proof), "gpt:7", "msg"), Ok(Some("s".into())));
        assert!(verify_reconcile_credential(Some("s"), None, None,
            Some("maybe_submitted"), None, "gpt:7", "msg").is_err());
        assert!(verify_reconcile_credential(Some("s"),
            Some("gpt:8"), Some(&fp), None, None, "gpt:7", "msg").is_err());
        assert!(verify_reconcile_credential(Some("s"),
            Some("gpt:7"), Some("bad"), None, None, "gpt:7", "msg").is_err());
        let mut other = proof.clone(); other.session = "x".into();
        assert!(verify_reconcile_credential(Some("s"),
            Some("gpt:7"), Some(&fp), None, Some(&other),
            "gpt:7", "msg").is_err());
        // Parse: busy+minimized, fail-closed variants.
        let ok = parse_reconcile_snapshot(
            r#"{"reconcile":true,"session":"s","busy":true,"minimized":true,"rows":[{"role":"user","text":"b"},{"role":"user","text":"msg"}]}"#).unwrap();
        assert!(ok.busy && ok.minimized == Some(true));
        assert!(parse_reconcile_snapshot(
            r#"{"session":"s","busy":true,"rows":[{"role":"user","text":"b"}]}"#).is_none());
        assert!(parse_reconcile_snapshot(
            r#"{"reconcile":true,"session":"","busy":true,"rows":[{"role":"user","text":"b"}]}"#).is_none());
    }
    #[test]
    fn history_changed_unique_tail_confirms_readback_proof() {
        let t = |r: &str, x: &str| Turn { role: r.into(), text: x.into() };
        let before = vec![t("user","a"), t("assistant","r1"),
                          t("user","b"), t("assistant","r2")];
        // Assistant history changed + window slid; exact echo
        // is newest user with a unique retained anchor.
        let after = vec![t("user","b"), t("assistant","rX"),
                         t("user","msg")];
        let scan = (Some("s".to_string()), after.clone());
        let proof = RecoverProof { session: "s".into(), body: None,
            message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"),
            reason: "history_changed".into(),
            stage: "readback".into(),
            pre_submit_users: vec!["a".into(), "b".into()] };
        assert!(reconcile_confirm_proof(&proof, &scan, &before, "msg"));
        // No real evidence / wrong session / extra user / no
        // echo: history change alone never confirms.
        let mut noev = proof.clone(); noev.pre_submit_users.clear();
        assert!(!reconcile_confirm_proof(&noev, &scan, &before, "msg"));
        assert!(!reconcile_confirm_proof(&proof,
            &(Some("x".into()), after.clone()), &before, "msg"));
        let extra = (Some("s".to_string()),
            vec![t("user","b"), t("user","other"), t("user","msg")]);
        assert!(!reconcile_confirm_proof(&proof, &extra, &before, "msg"));
        assert!(!reconcile_confirm_proof(&proof,
            &(Some("s".into()), before.clone()), &before, "msg"));
        // End to end in the adapter: sender Err16
        // history_changed must not veto the reread echo proof.
        let dir = std::env::temp_dir();
        let sender = dir.join(format!(
            "bridge2-hist-sender-{}.sh", std::process::id()));
        let ax = dir.join(format!(
            "bridge2-hist-ax-{}.sh", std::process::id()));
        std::fs::write(&sender, "#!/bin/sh\ncat >/dev/null\n\
            echo '{\"postwrite_check\":\"history_changed\"}'\nexit 16\n")
            .unwrap();
        std::fs::write(&ax, "#!/bin/sh\ncat >/dev/null\n\
            echo '{\"reconcile\":true,\"session\":\"s\",\"busy\":false,\
            \"rows\":[{\"role\":\"user\",\"text\":\"b\"},{\"role\":\
            \"assistant\",\"text\":\"rX\"},{\"role\":\"user\",\
            \"text\":\"msg\"}]}'\n").unwrap();
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt;
            for f in [&sender, &ax] {
                std::fs::set_permissions(f,
                    std::fs::Permissions::from_mode(0o755)).unwrap();
            } }
        let ad = GptAdapter { ax_bin: ax.clone(),
            sender_bin: sender.clone(),
            bundle_id: "com.example.app".into(),
            test_submissions: None };
        assert_eq!(ad.send_recover_proof("msg", &before, "gpt:7",
            Some(&proof), None),
            SendOutcome::Delivered("reread".into()));
        let _ = std::fs::remove_file(&sender);
        let _ = std::fs::remove_file(&ax);
    }
    #[test]
    fn historical_same_body_not_delivered() {
        let t = vec![Turn {
            role: "user".into(),
            text: "same".into(),
        }];
        assert!(!confirm_delivery(&t, &t, "same"));
    }
    #[test]
    fn containing_f02() {
        // F02 contains, but empty before (no boundary) still false;
        // wrapped new user after real boundary confirms; historical
        // contains without count increase does not.
        let b = vec![Turn{role:"assistant".into(),text:"ready".into()}];
        let mut a=b.clone(); a.push(Turn{role:"user".into(),text:"prefix hi suffix".into()});
        assert!(confirm_delivery(&b,&a,"hi"));
        assert!(!confirm_delivery(&[],&a,"hi"));
        assert!(!confirm_delivery(&a,&a,"hi"));
        let mut expanded = vec![Turn {role:"user".into(), text:"old hi".into()}];
        expanded.extend(a.clone());
        assert!(confirm_delivery(&b,&expanded,"hi"));
        assert!(!confirm_delivery(&b,&expanded[..2],"hi"));
        let repeat = Turn { role:"user".into(), text:"继续".into() };
        let old = vec![repeat.clone(), b[0].clone(), repeat.clone()];
        let mut changed = old.clone();
        changed[1].text = "rerendered".into();
        changed.push(a[1].clone());
        assert!(!confirm_delivery(&old,&changed,"hi"));
        assert!(!unique_tail_confirm(&old,&["继续".into(),"继续".into()],
            &[repeat,a[1].clone()],"hi"));
        expanded.push(a[1].clone());
        assert!(!confirm_delivery(&b,&expanded,"hi"));
    }
    #[test]
    fn echo() {
        let b = vec![Turn { role: "assistant".into(), text: "ready".into() }];
        let mut a = b.clone();
        a.push(Turn { role: "user".into(), text: "hi".into() });
        assert!(confirm_delivery(&b, &a, "hi"));
        assert!(!confirm_delivery(&[], &a, "hi"));
        assert!(!confirm_delivery(&a, &a, "hi"));
        let unrelated = vec![Turn { role: "user".into(), text: "hi".into() }];
        assert!(!confirm_delivery(&b, &unrelated, "hi"));
    }
}
