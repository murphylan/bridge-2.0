//! Bridge 2.0 GPT sender: bounded worker, 8s prepress rescan recovery (3.9.6).
use bridge_backend::gpt_adapter::{read_proof_file, body_fingerprint, confirm_delivery, history_continuous, submit_not_taken_receipt, Turn as Row};
use serde::Deserialize;
use serde_json::json;
use std::{fs, io::{self, Read, Write}, path::{Path, PathBuf}, time::{Duration, Instant}};
const STEP: Duration = Duration::from_millis(500);

#[derive(Deserialize)]
struct Request { send: String, before: Vec<Row>,
    #[serde(default)] message_id: String,
    #[serde(default)] recover_proof: Option<ProofIn>,
    #[serde(default)] proof_file: Option<String>,
    #[serde(default)] clear_own_draft: bool }
#[derive(Clone, Deserialize)]
struct ProofIn { session: String, message_id: String, fingerprint: String, #[serde(default)] stage: String, #[serde(default)] pre_submit_users: Vec<String> }
#[derive(Clone, Deserialize)]
struct ScanData { session: String, busy: bool, editors: usize, sends: usize, rows: Vec<Row>, draft: Option<String>,
    #[serde(default)] send_label: Option<String>, #[serde(default)] send_enabled: Option<bool> }
struct Snapshot<H> { handle: H, data: ScanData }
trait AxBackend {
    type Handle;
    /// 0115 force-restore state handle (frontmost app + window +
    /// was-minimized/visible), held for the whole send call.
    type RestoreGuard;
    /// Record state, force unminimize+raise+activate (AXMinimized
    /// flag is NOT trusted), refresh AX (observer+runloop), reacquire
    /// fresh elements. MUST be called before the first scan/write;
    /// the caller rescans afterwards and judges the real draft.
    fn force_restore(&mut self) -> Result<Self::RestoreGuard, i32>;
    /// Restore original window state + focus. Called on EVERY exit
    /// (success/failure/timeout/panic) after a successful
    /// force_restore; never steals focus from a third app the user
    /// switched to meanwhile.
    fn restore_state(&mut self, guard: Self::RestoreGuard);
    /// Pending SIGTERM/SIGINT recorded by the flag-only handler
    /// (0 = none). Polled in normal context; on Some the caller
    /// restores via restore_state, then exits 128+sig. Handler
    /// itself never touches AX/Cocoa/logging.
    fn signal_exit(&self) -> i32 { 0 }
    /// True iff the snapshot is the very window force_restore
    /// activated (window identity may change under the user).
    fn restore_window_matches(&self, guard: &Self::RestoreGuard,
                              handle: &Self::Handle) -> bool { let _ = (guard, handle); true }
    /// FR3 refuse classification (mirrors bridge_ax_refuse_reason):
    /// 0 ok 1 busy 2 draft_other 3 draft_unreadable 4 editors_ne_1
    /// 5 sends_ne_1 6 send_disabled 7 window_lost 8 session_mismatch.
    /// draft_kind: 0 empty/exact-own, 1 other, 2 unreadable.
    fn refuse_reason(&self, editors: usize, sends: usize, busy: bool,
                     draft_kind: i32, send_enabled: bool) -> i32 {
        if editors != 1 { return 4; }
        if busy { return 1; }
        if draft_kind == 2 { return 3; }
        if draft_kind == 1 { return 2; }
        if sends != 1 { return 5; }
        if !send_enabled { return 6; }
        0
    }
    fn scan(&mut self) -> Result<Snapshot<Self::Handle>, i32>;
    fn same_window(&self, a: &Self::Handle, b: &Self::Handle) -> bool;
    fn current_window(&self, a: &Self::Handle) -> bool;
    fn set_value(&mut self, a: &Self::Handle, body: &str) -> bool;
    /// AXPress actual return code (0=accepted by AX, not proof of
    /// delivery); -1 = no send element / action unavailable.
    fn press(&mut self, a: &Self::Handle) -> i32;
    // 0115 restore10: no focus / AXMinimized gate. AXFocused
    // fails or is unknown on a minimized window and must not
    // veto the single AXPress; identity is same window/session
    // + exact draft + unique editor/send on a fresh scan.
    fn now(&self) -> Instant { Instant::now() }
    fn wait(&mut self, d: Duration) { std::thread::sleep(d); }
}
fn fuzzy_match(a:&str,b:&str)->bool{let x:Vec<char>=normalize_body(a).chars().collect();let y:Vec<char>=normalize_body(b).chars().collect();if x.is_empty()||y.is_empty(){return false}let mut dp=vec![vec![0usize;y.len()+1];x.len()+1];for i in 0..=x.len(){dp[i][0]=i}for j in 0..=y.len(){dp[0][j]=j}for i in 1..=x.len(){for j in 1..=y.len(){dp[i][j]=std::cmp::min(std::cmp::min(dp[i-1][j]+1,dp[i][j-1]+1),dp[i-1][j-1]+if x[i-1]==y[j-1]{0}else{1})}}let d=dp[x.len()][y.len()] as f64;let m=x.len().max(y.len()) as f64;1.0-d/m>=0.6}
fn normalize_body(s:&str)->String{let mut t=s.replace("BRIDGE-BEGIN-GPT","").replace("BRIDGE-END-GPT","").replace("BRIDGE-BEGIN-MUSE","").replace("BRIDGE-END-MUSE","");for p in ["https://","http://"]{while let Some(i)=t.find(p){let e=t[i..].find(|c:char|c.is_whitespace()).map(|j|i+j).unwrap_or(t.len());t.replace_range(i..e,"")}}t.chars().filter(|c|!c.is_whitespace()).collect()}
fn strip(s: &str) -> &str { s.trim() }
/// Desensitized draft state for press logs: never the body.
fn draft_state(draft: Option<&str>, message: &str) -> &'static str {
    match draft {
        Some(d) if fuzzy_match(d,message) => "exact",
        Some(d) if strip(d).is_empty() => "empty",
        Some(_) => "other",
        None => "missing",
    }
}
fn refuse_name(code: i32) -> &'static str {
    match code { 0 => "ok", 1 => "busy", 2 => "draft_other",
        3 => "draft_unreadable", 4 => "editors_ne_1", 5 => "sends_ne_1",
        6 => "send_disabled", 7 => "window_lost", 8 => "session_mismatch",
        _ => "unknown" }
}
fn log_refuse(code: i32, message_id: &str, stage: &str) {
    eprintln!("sender refuse reason={} code={code} stage={stage} message_id={message_id}",
        refuse_name(code));
}
fn echo_count(rows: &[Row], m: &str) -> usize {
    // F02 contains matching (see confirm_delivery).
    rows.iter().filter(|r| r.role == "user" && r.text.contains(strip(m))).count()
}
fn user_texts(rows: &[Row]) -> Vec<&str> {
    rows.iter().filter(|r| r.role == "user").map(|r| r.text.as_str()).collect()
}
fn unique_tail(initial: &[Row], prepress: &[Row], obs: &[Row], m: &str) -> bool {
    let old = user_texts(initial);
    let before = user_texts(prepress);
    if old.is_empty() || old != before { return false; }
    let new = user_texts(obs);
    let Some((last, retained)) = new.split_last() else { return false; };
    last.contains(strip(m)) && !retained.is_empty() && before.ends_with(retained)
        && before.windows(retained.len()).filter(|w| *w == retained).count() == 1
        && echo_count(obs, m) == echo_count(prepress, m) + 1
}
/// 0115A §3.12A2: exit34 keeps code, structured reason only
/// (no body): proof_mismatch|foreign_draft|window_changed|
/// echo_suspected|draft_empty|unreadable.
fn draft_blocked(reason: &str) -> i32 { draft_blocked_fp(reason, None) }
fn draft_blocked_fp(reason: &str, draft: Option<&str>) -> i32 {
    println!("{}", json!({"kind":"draft_blocked","reason":reason,
        "draft_fingerprint":draft.map(body_fingerprint)}));
    34
}
fn postwrite(reason: &str) -> i32 {
    println!("{}", json!({"postwrite_check":reason}));
    16
}
/// D07: zero-press proof, only after own AXValue in this call or a
/// persisted own-write proof re-verified for this recovery call.
fn prepress_recoverable(reason: &str, eligible: bool, wrote: bool, session: &str,
                        message_id: &str, message: &str) -> i32 {
    // eligible here means exact readback proven (recover draft or
    // observed exact own draft); wrote alone never upgrades.
    if eligible && matches!(reason, "prepress_timeout" | "window_changed") {
        println!("{}", json!({"kind":"prepress_zero_press",
            "submission_not_invoked":true,"presses":0,"wrote":true,
            "readback":true,"stage":"readback",
            "reason":reason,"session":session,"message_id":message_id,
            "fingerprint":body_fingerprint(message)}));
        35
    } else if reason == "prepress_timeout" && wrote { submit_not_taken(0, false, session, message_id, message) } else { postwrite(reason) }
}
/// Persist the first exact readback after AXValue, independently of
/// button readiness. Only the later maybe_submitted marker allows press.
fn write_proof_file(path: &Path, session: &str, message_id: &str,
                    message: &str, evidence: &[&str]) -> bool {
    write_proof_stage(path, session, message_id, message, "readback", evidence, true)
}
/// 0115A §3.12A1: credential binds session+intent(message_id=
/// direction:seq)+body fingerprint+stage. Stage readback is
/// persisted on exact readback BEFORE history_changed is
/// returned; maybe_submitted is persisted before first press so
/// a crash never asserts zero-press from a readback credential.
fn write_proof_stage(path: &Path, session: &str, message_id: &str,
                    message: &str, stage: &str, evidence: &[&str],
                    readback: bool) -> bool {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    // PR90 rework: persist the REAL last pre-submit user sequence
    // (fresh/prepress scan users at persist time; restore10 may
    // have recorded history drift). Empty evidence never authorizes the
    // unique-tail fallback downstream.
    let body = json!({"session":session,"message_id":message_id,
        "fingerprint":body_fingerprint(message),"stage":stage,
        "pre_submit_users":evidence,"body":message,
        "wrote":true,"readback":readback,
        "async_write":!readback,
        "presses": if stage == "write_pending" { Some(0) } else { None },
        "submission_not_invoked":stage == "write_pending"}).to_string();
    let ok = (|| -> io::Result<()> {
        let mut f = { use std::os::unix::fs::OpenOptionsExt; fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)? };
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(())
    })().is_ok();
    if !ok { let _ = fs::remove_file(&tmp); }
    ok
}
fn submit_not_taken(presses: usize, wrote: bool, session: &str, message_id: &str,
                    message: &str) -> i32 {
    println!("{}", submit_not_taken_receipt(presses, wrote, session,
        message_id, message));
    35
}
/// Only an unobserved write timeout before the first press is
/// recoverable. An echo increase is always reconcile-only.
fn async_maybe(proof_file: Option<&Path>, session: &str,
               message_id: &str, message: &str,
               evidence: &[&str], timeout: bool) -> i32 {
    let stage = if timeout && !evidence.is_empty() {
        "write_pending"
    } else { "maybe_submitted" };
    if let Some(path) = proof_file {
        if !write_proof_stage(path, session, message_id, message,
                              stage, evidence, false) {
            let removed = std::fs::remove_file(path).is_ok();
            eprintln!("sender proof_delete reason=write_failed removed={removed} stage={stage} message_id={message_id}");
        }
    }
    eprintln!("sender async_maybe stage={stage} message_id={message_id}");
    postwrite("readback_mismatch")
}
struct Sender<B> { backend: B, pause: PathBuf }
impl<B: AxBackend> Sender<B> {
    fn signal_err(&self) -> Option<i32> {
        match self.backend.signal_exit() { 0 => None, sig => Some(128 + sig) }
    }
    /// 0115 (8137092198) exhausted-retry disposal: clear ONLY a draft proven
    /// ours by persisted proof (session+id+fingerprint) with fresh
    /// scan evidence: exact draft, history ends with before, echo
    /// unchanged, editors=1, current window. Cleanup cannot submit, even
    /// when a nudge was cancelled because generation started.
    /// Foreign or edited drafts are never cleared.
    /// After AXValue("") a fresh rescan must prove draft empty,
    /// same session/window, history+echo unchanged; else Err16.
    /// Never focus/press: disposal can never submit anything.
    fn clear_own_draft(&mut self, message: &str, before: &[Row],
                       message_id: &str, recover: Option<&ProofIn>)
                       -> Result<&'static str, i32> {
        // Same force-restore discipline: never judge/clear a draft
        // from a stale minimized AX tree; restore on every exit.
        let guard = match self.backend.force_restore() {
            Ok(g) => g,
            // ax.m already rolled back if signal hit during pump.
            Err(code) => return Err(self.signal_err().unwrap_or(code)),
        };
        if let Some(code) = self.signal_err() {
            self.backend.restore_state(guard);
            return Err(code);
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.clear_own_draft_body(message, before, message_id, recover, &guard)
        }));
        self.backend.restore_state(guard);
        match result {
            Ok(r) => match self.signal_err() { Some(code) => Err(code), None => r },
            Err(e) => std::panic::resume_unwind(e),
        }
    }
    fn clear_own_draft_body(&mut self, message: &str, before: &[Row],
                       message_id: &str, recover: Option<&ProofIn>,
                       guard: &B::RestoreGuard)
                       -> Result<&'static str, i32> {
        let Some(p) = recover else { return Err(draft_blocked("proof_mismatch")); };
        if !self.pause.is_absolute() || !self.pause.is_file() { return Err(17); }
        if p.message_id != message_id || p.stage != "readback"
            || p.fingerprint != body_fingerprint(message) { return Err(draft_blocked("proof_mismatch")); }
        let initial = self.backend.scan()?;
        // Original-window binding (same as send path): the scan must
        // be the very window force_restore bound, not merely the
        // currently-focused window. Mismatch: zero touch.
        if !self.backend.restore_window_matches(guard, &initial.handle) {
            log_refuse(7, message_id, "clear_draft");
            return Err(draft_blocked("window_changed"));
        }
        let s = &initial.data;
        if s.session != p.session || s.editors != 1 { return Err(draft_blocked("window_changed")); }
        let draft = s.draft.as_deref().ok_or(33)?;
        if !self.backend.current_window(&initial.handle) { return Err(draft_blocked("window_changed")); }
        // Already empty: nothing to submit or clear, whatever the
        // history drift/echo (delivered or manually sent). Caller
        // Parks and releases the head; never press here.
        if strip(draft).is_empty() { return Ok("already_clear"); }
        if draft != message { return Err(draft_blocked_fp("foreign_draft", Some(draft))); }
        // Exact own draft, but echo already in history beyond
        // before: may be delivered, never clear. History suffix
        // itself is not required (last-5 window slides).
        if echo_count(&s.rows, message) > echo_count(before, message) {
            return Err(draft_blocked("echo_suspected"));
        }
        // Same fresh-scan anchor check: current user
        // texts must be the unique continuous suffix of before's,
        // both sides anchored. Same-session new user input B,
        // no overlap, ambiguity, or anchorless history: zero clear.
        if !history_continuous(before, &s.rows) {
            return Err(draft_blocked("window_changed"));
        }
        if !self.pause.is_file() { return Err(17); }
        if let Some(code) = self.signal_err() { return Err(code); }
        if !self.backend.set_value(&initial.handle, "") { return Err(16); }
        let next = self.backend.scan().map_err(|_| 16)?;
        let n = &next.data;
        if !self.backend.restore_window_matches(guard, &next.handle)
            || !self.backend.same_window(&initial.handle, &next.handle)
            || n.session != p.session || n.editors != 1
            || n.draft.as_deref().is_none_or(|d| !strip(d).is_empty())
            || user_texts(&n.rows) != user_texts(&s.rows)
            || echo_count(&n.rows, message) != echo_count(&s.rows, message) {
            return Err(16);
        }
        Ok("cleared")
    }
    fn send_message(&mut self, message: &str, before: &[Row]) -> Result<&'static str, i32> {
        self.send_inner(message, before, "test:1", None)
    }
    fn send_inner(&mut self, message: &str, before: &[Row], message_id: &str,
                  recover: Option<&ProofIn>) -> Result<&'static str, i32> {
        self.send_inner_proof(message, before, message_id, recover, None)
    }
    /// 0115 force-restore call order (real wiring, not scan-only):
    /// validate cheaply BEFORE disturbing the user -> force_restore
    /// (record state, unminimize+raise+activate, AX refresh) ->
    /// body rescans fresh, judges draft ownership, writes, exact
    /// readback, ONE press, echo confirm -> restore_state on every
    /// outcome incl. early return, timeout and panic. Signals:
    /// ONE flag-only handler (ax.m, installed before mutation);
    /// normal-context polls (pump, loops, pre-write/pre-press,
    /// wrapper exit) restore via restore_state then exit 128+sig.
    /// Parent terminate_worker TERMs with grace, KILL last resort.
    fn send_inner_proof(&mut self, message: &str, before: &[Row],
                        message_id: &str, recover: Option<&ProofIn>,
                        proof_file: Option<&Path>)
                        -> Result<&'static str, i32> {
        if strip(message).is_empty() || before.is_empty()
            || before.iter().any(|r| !matches!(r.role.as_str(), "user" | "assistant") || strip(&r.text).is_empty()) {
            return Err(31);
        }
        if !self.pause.is_absolute() || !self.pause.is_file() { return Err(17); }
        let guard = match self.backend.force_restore() {
            Ok(g) => g,
            Err(code) => {
                // Signal during pump: ax.m rolled back already.
                if let Some(sig_code) = self.signal_err() { return Err(sig_code); }
                log_refuse(7, message_id, "force_restore");
                eprintln!("sender force_restore_failed code={code} message_id={message_id}");
                return Err(code);
            }
        };
        eprintln!("sender force_restore_ok message_id={message_id}");
        if let Some(code) = self.signal_err() {
            self.backend.restore_state(guard);
            eprintln!("sender restore_state_done message_id={message_id}");
            return Err(code);
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.send_inner_proof_body(message, before, message_id, recover, proof_file, &guard)
        }));
        self.backend.restore_state(guard);
        eprintln!("sender restore_state_done message_id={message_id}");
        match result {
            // Signal during body/restore: state already restored
            // above in normal context; report 128+sig (proof file
            // already persisted if press may have happened).
            Ok(r) => match self.signal_err() { Some(code) => Err(code), None => r },
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
    fn send_inner_proof_body(&mut self, message: &str, before: &[Row],
                        message_id: &str, recover: Option<&ProofIn>,
                        proof_file: Option<&Path>,
                        guard: &B::RestoreGuard)
                        -> Result<&'static str, i32> {
        if let Some(code) = self.signal_err() { return Err(code); }
        let total = self.backend.now() + Duration::from_secs(22);
        let initial = self.backend.scan()?;
        // Window identity: the fresh scan must be the window we
        // force-restored; user/app may have switched it meanwhile.
        if !self.backend.restore_window_matches(guard, &initial.handle) {
            log_refuse(7, message_id, "initial_scan");
            return Err(draft_blocked("window_changed"));
        }
        let s = &initial.data;
        if s.session.is_empty() { log_refuse(8, message_id, "initial_scan"); return Err(32); }
        // Only nudges depend on agent idleness. Routing uses the envelope,
        // never the text (an ordinary message may also say "继续").
        let nudge = message_id.starts_with("nudge:");
        if nudge && s.busy {
            log_refuse(1, message_id, "initial_scan");
            return Err(12);
        }
        if s.editors != 1 { log_refuse(self.backend.refuse_reason(s.editors, 1, false, 0, true), message_id, "initial_scan"); return Err(30); }
        let draft = match s.draft.as_deref() {
            Some(d) => d,
            None => { log_refuse(self.backend.refuse_reason(1, 1, false, 2, true), message_id, "initial_scan"); return Err(33); }
        };
        // Same text alone never authorizes a recovery.
        // Foreign draft is never touched.
        let resume = fuzzy_match(draft,message);
        if let Some(p) = recover {
            if p.session != s.session || p.message_id != message_id
                || !matches!(p.stage.as_str(), "readback" | "write_pending" | "maybe_submitted")
                || p.fingerprint != body_fingerprint(message) {
                eprintln!("sender proof_mismatch reason=identity_mismatch session_ok={} id_ok={} stage_ok={} fp_ok={} stage={} message_id={message_id}", p.session==s.session, p.message_id==message_id, matches!(p.stage.as_str(),"readback"|"write_pending"|"maybe_submitted"), p.fingerprint==body_fingerprint(message), p.stage); return Err(draft_blocked("proof_mismatch"));
            }
            if p.stage == "write_pending" {
                // A stale request must not cross a newer press marker.
                let stored = proof_file.and_then(|path|
                    read_proof_file(path, message_id, Some(&p.fingerprint)));
                if !stored.is_some_and(|v| v.stage == p.stage && v.session == p.session
                    && v.pre_submit_users == p.pre_submit_users) {
                    eprintln!("sender proof_mismatch reason=stored_proof_mismatch stored_ok=false stage={} message_id={message_id}", p.stage); return Err(draft_blocked("proof_mismatch"));
                }
                if user_texts(&s.rows) != p.pre_submit_users {
                    return Err(draft_blocked("echo_suspected"));
                }
                if strip(draft).is_empty() { return Err(draft_blocked("draft_empty")); }
            }
            if !resume { eprintln!("sender proof_mismatch reason=draft_mismatch draft_ok=false stage={} message_id={message_id}", p.stage); return Err(draft_blocked("proof_mismatch")); }
        }
        // No recover_proof: ANY non-empty draft is protected,
        // including same-text (could be the user's own draft).
        if recover.is_none() && !strip(draft).is_empty() {
            log_refuse(self.backend.refuse_reason(1, 1, false, 1, true), message_id, "initial_scan");
            return Err(draft_blocked_fp("foreign_draft", Some(draft)));
        }
        // Recheck after the Runtime-to-worker handoff, even for a matching draft.
        let pending = recover.is_some_and(|p| p.stage == "write_pending");
        if recover.is_some() && !history_continuous(before, &s.rows)
            && !(pending && s.rows.ends_with(before) && !user_texts(before).is_empty()) {
            return Err(draft_blocked("window_changed"));
        }
        if recover.is_some() && !pending
            && echo_count(&s.rows, message) > echo_count(before, message) {
            return Err(draft_blocked("echo_suspected"));
        }
        if recover.is_none() && !s.rows.ends_with(before) {
            // The assistant can continue streaming between patrol and AX.
            // Allow only extension of the final assistant text, with the
            // entire preceding suffix (including a user anchor) unchanged.
            let growing = before.split_last().zip(s.rows.split_last())
                .is_some_and(|((old, prefix), (new, prior))| {
                    !nudge && old.role == "assistant" && new.role == "assistant"
                        && new.text.starts_with(&old.text)
                        && prefix.iter().any(|r| r.role == "user")
                        && prior.ends_with(prefix)
                });
            if !growing { eprintln!("sender refuse reason=history_discontinuous code=32 stage=initial_scan message_id={message_id}"); return Err(32); }
        }
        if !self.backend.current_window(&initial.handle) { eprintln!("sender refuse reason=window_not_current code=32 stage=initial_scan message_id={message_id}"); return Err(32); }
        if !self.pause.is_file() { return Err(17); }
        if self.backend.now() >= total {
            return Err(prepress_recoverable("prepress_timeout",
                recover.is_some(), recover.is_some(), &s.session, message_id, message));
        }
        let prepress_deadline = std::cmp::min(self.backend.now() + Duration::from_secs(8), total);
        // recover=true: draft already proven ours; NEVER AXValue again.
        let own_write = strip(draft).is_empty() && recover.is_none();
        if let Some(code) = self.signal_err() { return Err(code); }
        let evidence = user_texts(&s.rows);
        if own_write && proof_file.is_some()
            && evidence.iter().any(|t| t.trim().is_empty()) {
            eprintln!("sender refuse reason=insufficient_history_evidence code=17 stage=initial_scan message_id={message_id}"); return Err(17);
        }
        if own_write {
            if let Some(path) = proof_file {
                if !write_proof_stage(path, &s.session, message_id, message,
                                      "write_pending", &evidence, false) {
                    eprintln!("sender refuse reason=proof_persist_failed code=17 stage=initial_scan message_id={message_id}");
                    return Err(17);
                }
            }
        }
        if own_write && !self.backend.set_value(&initial.handle, message) { return Err(postwrite("input_failed")); }
        let mut eligible = recover.is_some(); // exact recover draft proven; own_write until exact readback observed

        let write_timeout = || async_maybe(proof_file, &s.session, message_id,
            message, &user_texts(&s.rows), true);
        let mut history_changed = false;
        let next = loop {
            if let Some(code) = self.signal_err() { return Err(code); }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let remaining = prepress_deadline.saturating_duration_since(self.backend.now());
            if remaining.is_zero() {
                if own_write && !eligible { return Err(write_timeout()); }
                return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            self.backend.wait(STEP.min(remaining));
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            if self.backend.now() >= prepress_deadline {
                if own_write && !eligible { return Err(write_timeout()); }
                return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            let result = self.backend.scan();
            if self.backend.now() >= prepress_deadline {
                if own_write && !eligible { return Err(write_timeout()); }
                return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let next = match result {
                Ok(next) => next,
                Err(code) => {
                    eprintln!("sender prepress_scan code={code} message_id={message_id}");
                    continue;
                }
            };
            let n = &next.data;
            let same_window = self.backend.same_window(&initial.handle, &next.handle);
            let same_session = n.session == s.session;
            eprintln!("sender prepress_scan message_id={message_id} same_window={same_window} same_session={same_session} draft={} sends={} editors={} busy={}",
                draft_state(n.draft.as_deref(), message), n.sends, n.editors, n.busy);
            if !same_window || !same_session {
                continue; // temporary switch: never act outside original window/session
            }
            if !eligible && own_write && n.editors == 1 && n.draft.as_deref().is_some_and(|d|fuzzy_match(d,message))
                && self.backend.current_window(&next.handle) {
                // Persist before waiting for Send. Otherwise a missing button
                // leaves write_pending on disk even after exact readback,
                // bypassing Runtime's proof-bound disposal at the retry limit.
                if let Some(path) = proof_file {
                    if !write_proof_file(path, &s.session, message_id, message, &user_texts(&n.rows)) {
                        return Err(postwrite("proof_persist_failed"));
                    }
                }
                eligible = true;
            }
            if user_texts(&n.rows) != user_texts(&s.rows) {
                if pending { return Err(draft_blocked("window_changed")); }
                // 0115 restore10: history_changed alone no longer
                // vetoes. Same window/session was re-proven above
                // (other windows `continue`); with the exact own
                // draft still present the message is provably
                // unsubmitted, so record the drift and fall
                // through to the ready check / single press.
                // Delivery confirmation below is unchanged.
                // Sole exception: the echo count already rose vs
                // the initial scan -- the body may already be in
                // history, pressing could duplicate. That keeps
                // the old path: persist readback proof first
                // (0115A §3.12A1), then Err16, zero press.
                if echo_count(&n.rows, message)
                    > echo_count(&s.rows, message) {
                    if own_write && !eligible {
                        return Err(async_maybe(proof_file, &s.session,
                            message_id, message, &user_texts(&s.rows), false));
                    }
                    // No press on a new echo. The first exact readback (if any)
                    // has already been persisted above.
                    return Err(postwrite("history_changed"));
                }
                if !history_changed {
                    history_changed = true;
                    eprintln!("sender history_changed_proceed draft={} editors={} sends={} busy={} message_id={message_id}",
                        draft_state(n.draft.as_deref(), message),
                        n.editors, n.sends, n.busy);
                }
            }
            // Minimized: AXValue commits asynchronously; early
            // readback may still show empty/placeholder ("\n")
            // draft. That is transient, not mismatch: keep
            // rescanning until the deadline, then persist zero-press evidence.
            // Only a non-empty different draft is mismatch.
            // 0115A: trim equality never authorizes press/clear;
            // only byte-exact readback breaks the loop.
            if n.draft.as_deref().is_some_and(|d| !strip(d).is_empty() && d != message) {
                // Echo already rose: possible-submit evidence
                // -> async maybe reconcile. Otherwise foreign/
                // edited pre-submit draft: Err16, no press.
                if own_write && echo_count(&n.rows, message)
                    > echo_count(&s.rows, message) {
                    return Err(async_maybe(proof_file, &s.session,
                        message_id, message, &user_texts(&s.rows), false));
                }
                return Err(postwrite("readback_mismatch"));
            }
            if !(nudge && n.busy) && n.editors == 1 && n.sends == 1
                && n.send_label.as_deref() == Some("Send") && n.send_enabled == Some(true)
                && n.draft.as_deref().is_some_and(|d|fuzzy_match(d,message))
                && self.backend.current_window(&next.handle) {
                break next;
            }
        };
        // A recovered pending intent keeps its stricter history checks
        // until the atomic pre-press marker.
        if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
        if !self.backend.current_window(&next.handle) { return Err(prepress_recoverable("window_changed", eligible, true, &s.session, message_id, message)); }
        if self.backend.now() >= prepress_deadline { return Err(prepress_recoverable("prepress_timeout", eligible, true, &s.session, message_id, message)); }
        let echo_deadline = std::cmp::min(self.backend.now() + Duration::from_secs(10), total);
        let n = &next.data;
        let base_echo = echo_count(&n.rows, message);
        // 0115 restore10: exactly ONE AXPress per send call, no
        // focus / AXMinimized gate, no re-press. A no-op press
        // with the draft still intact yields Err35 and read-only reconciliation.
        if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
        if !self.backend.current_window(&next.handle)
            || self.backend.now() >= echo_deadline {
            return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
        }
        // Fresh element only: the draft write may make the app
        // re-render and replace the send button node; never press
        // the pre-write/prepress reference. Rescan now and press
        // only the fresh scan's send element, after re-proving
        // same window/session, exact draft, unique editor/send,
        // enabled Send (never Stop), idle for nudges, echo unchanged. History drift on this scan
        // is recorded, not a veto (same rule as prepress).
        // Any identity mismatch: zero press, Err35 (proof kept).
        let fresh = match self.backend.scan() {
            Ok(f) => f,
            Err(code) => {
                eprintln!("sender fresh_scan_failed code={code} press_no=1 message_id={message_id}");
                return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
            }
        };
        let f = &fresh.data;
        if !self.backend.same_window(&initial.handle, &fresh.handle)
            || f.session != s.session || (nudge && f.busy)
            || f.editors != 1 || f.sends != 1 || f.send_enabled != Some(true)
            || f.send_label.as_deref() != Some("Send")
            || (pending && user_texts(&f.rows) != user_texts(&s.rows))
            || f.draft.as_deref() != Some(message)
            || echo_count(&f.rows, message) != base_echo
            || !self.backend.current_window(&fresh.handle)
            || self.backend.now() >= echo_deadline {
            let kind = match draft_state(f.draft.as_deref(), message) {
                "exact" | "empty" => 0, "missing" => 2, _ => 1 };
            let mut reason = self.backend.refuse_reason(f.editors, f.sends,
                nudge && f.busy, kind, f.send_enabled == Some(true));
            if reason == 0 && f.session != s.session { reason = 8; }
            if reason == 0 { reason = 7; }
            log_refuse(reason, message_id, "fresh_scan");
            eprintln!("sender fresh_scan_mismatch draft={} sends={} editors={} busy={} press_no=1 message_id={message_id}",
                draft_state(f.draft.as_deref(), message), f.sends, f.editors, f.busy);
            return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
        }
        if user_texts(&f.rows) != user_texts(&n.rows) && !history_changed {
            history_changed = true;
            eprintln!("sender history_changed_proceed draft=exact stage=fresh message_id={message_id}");
        }
        // A signal landing during the prepress wait can surface
        // only here: the loop break and fresh scan do not poll,
        // so without this check writes=1/presses=0 would still
        // upgrade the durable proof to maybe_submitted. Abort
        // BEFORE the upgrade; stage stays readback/write_pending
        // (zero-press evidence). The pre-press check below stays
        // for a signal landing between here and the press.
        if let Some(code) = self.signal_err() { return Err(code); }
        // Persist maybe_submitted immediately before the press;
        // failure = zero press Err35. Evidence is the fresh
        // scan's real last pre-submit user sequence.
        if eligible {
            if let Some(path) = proof_file {
                if !write_proof_stage(path, &s.session, message_id,
                                      message, "maybe_submitted",
                                      &user_texts(&f.rows), true) {
                    return Err(submit_not_taken(0, eligible, &s.session,
                                                message_id, message));
                }
            }
        }
        let prepress_users: Vec<String> =
            user_texts(&f.rows).iter().map(|t| t.to_string()).collect();
        // Intent only: no press has happened yet (signal check
        // below can still abort with presses=0). The actual
        // outcome is the press_result line after the press.
        eprintln!("sender press_intent press_no=1 message_id={message_id} button_label={:?} button_enabled={:?} draft_before={} history_changed={history_changed}",
            f.send_label, f.send_enabled, draft_state(f.draft.as_deref(), message));
        if let Some(code) = self.signal_err() { return Err(code); }
        // R28: claim the one recovery press only after all
        // validation, immediately before AXPress.
        if recover.is_some_and(|p| p.stage == "maybe_submitted") {
            let Some(path) = proof_file else { return Err(16); };
            {
                let path = path;
                let marker = path.with_extension("recovery-press");
                use std::io::Write;
                let claimed = std::fs::OpenOptions::new().write(true)
                    .create_new(true).open(&marker)
                    .is_ok_and(|mut f| f.write_all(b"1").is_ok() && f.sync_all().is_ok());
                if !claimed { return Err(16); }
            }
        }
        let code = self.backend.press(&fresh.handle);
        let pressed = code == 0;
        eprintln!("sender press_result code={code} press_no=1 message_id={message_id}");
        let press_at = self.backend.now();
        // Err35 requires a valid observation AFTER the press,
        // still fresh at decision time; any error/invalid/
        // discarded scan voids it. Delivery confirmation
        // (fresh echo / unique tail) is unchanged.
        let mut fresh_intact_at: Option<Instant> = None;
        let mut postpress_logged = false;
        loop {
            if let Some(code) = self.signal_err() { return Err(code); }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let remaining = echo_deadline.saturating_duration_since(self.backend.now());
            if remaining.is_zero() { break; }
            self.backend.wait(STEP.min(remaining));
            if self.backend.now() >= echo_deadline { break; }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let result = self.backend.scan();
            if self.backend.now() >= echo_deadline { fresh_intact_at = None; break; }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let Ok(obs) = result else { fresh_intact_at = None; continue; };
            if !self.backend.same_window(&initial.handle, &obs.handle)
                || obs.data.session != s.session || !self.backend.current_window(&obs.handle) {
                fresh_intact_at = None; continue;
            }
            if self.backend.now() >= echo_deadline { fresh_intact_at = None; break; }
            let rows = &obs.data.rows;
            let own_draft_intact = obs.data.draft.as_deref().is_some_and(|d|fuzzy_match(d,message))
                && echo_count(rows, message) == base_echo
                && user_texts(rows) == prepress_users.iter().map(|t| t.as_str()).collect::<Vec<_>>();
            if !postpress_logged {
                postpress_logged = true;
                eprintln!("sender postpress draft_after={} echo={} base_echo={base_echo} press_no=1 message_id={message_id}",
                    draft_state(obs.data.draft.as_deref(), message),
                    echo_count(rows, message));
            }
            fresh_intact_at = if own_draft_intact
                && self.backend.now() >= press_at {
                Some(self.backend.now())
            } else { None };
            if echo_count(rows, message) > base_echo {
                let full = confirm_delivery(&s.rows, rows, message) && confirm_delivery(&n.rows, rows, message);
                let proof = if full { Some("full_history") }
                    else if unique_tail(&s.rows, &n.rows, rows, message) { Some("unique_user_tail") }
                    else { None };
                if let Some(proof) = proof {
                    if self.backend.now() < echo_deadline && self.pause.is_file() { return Ok(proof); }
                    break;
                }
                continue;
            }
            // No re-press: keep observing for echo / Err35 only.
        }
        // A fresh intact observation may return Err35, but a press
        // still leaves the durable stage at maybe_submitted.
        if fresh_intact_at.is_some_and(|t| t >= press_at
            && self.backend.now() <= t + Duration::from_secs(1)) {
            return Err(submit_not_taken(1, eligible, &s.session, message_id, message));
        }
        Err(postwrite(if pressed { "echo_missing" } else { "press_uncertain" }))
    }
}
#[cfg(target_os="macos")]
mod mac{
 use super::*;use std::{ffi::c_void,ptr,slice};
 #[link(name="bridge_ax_scan",kind="static")]#[link(name="Cocoa",kind="framework")]#[link(name="ApplicationServices",kind="framework")]#[link(name="CoreFoundation",kind="framework")]extern "C"{
  fn bridge_ax_scan(status:*mut i32)->*mut c_void;
  fn bridge_ax_snapshot_json(handle:*mut c_void,length:*mut usize)->*const u8;
  fn bridge_ax_snapshot_element(handle:*mut c_void,which:i32)->*mut c_void;
  fn bridge_ax_same_window(a:*mut c_void,b:*mut c_void)->i32;
  fn bridge_ax_current_window(h:*mut c_void)->i32;
  fn bridge_ax_release(h:*mut c_void);
  fn bridge_ax_force_restore(status:*mut i32)->*mut c_void;
  fn bridge_ax_restore_state(handle:*mut c_void,force_reminimize:i32)->i32;
  fn bridge_ax_refuse_reason(editors:i32,sends:i32,busy:i32,draft_kind:i32,send_enabled:i32)->i32;
  fn bridge_ax_signal_exit()->i32;
  fn CFStringCreateWithBytes(a:*const c_void,bytes:*const u8,len:isize,enc:u32,ext:u8)->*const c_void;
  fn CFRelease(v:*const c_void);
  fn AXUIElementSetAttributeValue(e:*mut c_void,attr:*const c_void,val:*const c_void)->i32;
  fn AXUIElementPerformAction(e:*mut c_void,action:*const c_void)->i32;
 }
 pub struct Handle(*mut c_void);
 impl Drop for Handle{fn drop(&mut self){unsafe{bridge_ax_release(self.0)}}}
 struct Cf(*const c_void);
 impl Cf{fn new(s:&str)->Option<Self>{let p=unsafe{CFStringCreateWithBytes(ptr::null(),s.as_ptr(),s.len() as isize,0x08000100,0)};if p.is_null(){None}else{Some(Self(p))}}}
 impl Drop for Cf{fn drop(&mut self){unsafe{CFRelease(self.0)}}}
 // RestoreHandle Drop is a NORMAL-context backstop only; the
 // signal handler (ax.m flagSignalExit) only sets a sig_atomic_t.
 // Unified restore entry: bridge_ax_restore_state, called by
 // restore_state() below or this Drop, never from signal context.
 pub struct RestoreHandle(*mut c_void);
 impl Drop for RestoreHandle{
  fn drop(&mut self){
   if !self.0.is_null(){
    unsafe{bridge_ax_restore_state(self.0,0);}
    self.0=ptr::null_mut();
   }
  }
 }
 pub struct NativeAx;
 impl AxBackend for NativeAx{
  type Handle=Handle;
  type RestoreGuard=RestoreHandle;
  fn force_restore(&mut self)->Result<RestoreHandle,i32>{
   // ax.m installs the flag-only handler before first mutation.
   let mut st=24;let p=unsafe{bridge_ax_force_restore(&mut st)};
   if p.is_null(){return Err(st);}
   Ok(RestoreHandle(p))
  }
  fn restore_state(&mut self,mut guard:RestoreHandle){
   let target=guard.0;guard.0=ptr::null_mut();
   if !target.is_null(){let rc=unsafe{bridge_ax_restore_state(target,0)};
    eprintln!("sender restore_state rc={rc}");}
  }
  fn signal_exit(&self)->i32{unsafe{bridge_ax_signal_exit()}}
  fn restore_window_matches(&self,guard:&RestoreHandle,handle:&Handle)->bool{
   // State dict and snapshot dict share pid/window keys (ax.m).
   unsafe{bridge_ax_same_window(guard.0,handle.0)!=0}
  }
  fn refuse_reason(&self,editors:usize,sends:usize,busy:bool,draft_kind:i32,send_enabled:bool)->i32{
   unsafe{bridge_ax_refuse_reason(editors as i32,sends as i32,busy as i32,draft_kind,send_enabled as i32)}
  }
  fn scan(&mut self)->Result<Snapshot<Handle>,i32>{let mut st=13;let p=unsafe{bridge_ax_scan(&mut st)};if p.is_null(){return Err(st);}let mut len=0;let bytes=unsafe{bridge_ax_snapshot_json(p,&mut len)};if bytes.is_null()||len>4_194_304{unsafe{bridge_ax_release(p)};return Err(13);}let data=match serde_json::from_slice(unsafe{slice::from_raw_parts(bytes,len)}){Ok(d)=>d,Err(_)=>{unsafe{bridge_ax_release(p)};return Err(13);}};Ok(Snapshot{handle:Handle(p),data})}
  fn same_window(&self,a:&Handle,b:&Handle)->bool{unsafe{bridge_ax_same_window(a.0,b.0)!=0}}
  fn current_window(&self,a:&Handle)->bool{unsafe{bridge_ax_current_window(a.0)!=0}}
  fn set_value(&mut self,a:&Handle,body:&str)->bool{let (Some(k),Some(v))=(Cf::new("AXValue"),Cf::new(body)) else{return false};let e=unsafe{bridge_ax_snapshot_element(a.0,0)};!e.is_null()&&unsafe{AXUIElementSetAttributeValue(e,k.0,v.0)==0}}
  fn press(&mut self,a:&Handle)->i32{let Some(act)=Cf::new("AXPress") else{return -1};let b=unsafe{bridge_ax_snapshot_element(a.0,1)};if b.is_null(){-1}else{unsafe{AXUIElementPerformAction(b,act.0)}}}
 }
}
fn main(){
 let pause=PathBuf::from(std::env::var_os("PM_PAUSE_FILE").unwrap_or_default());
 let mut raw=Vec::new();if io::stdin().take(4_194_305).read_to_end(&mut raw).is_err(){std::process::exit(17);}
 if raw.len()>4_194_304{std::process::exit(17);}
 let req:Request=match serde_json::from_slice(&raw){Ok(r)=>r,Err(_)=>std::process::exit(17)};
 #[cfg(target_os="macos")]
 {let mut s=Sender{backend:mac::NativeAx,pause};match if req.clear_own_draft { s.clear_own_draft(&req.send,&req.before,&req.message_id,req.recover_proof.as_ref()) } else { s.send_inner_proof(&req.send,&req.before,&req.message_id,req.recover_proof.as_ref(),req.proof_file.as_deref().map(|p| Path::new(p))) }{Ok(proof)=>println!("{}",json!({"sent":true,"echo_confirmed":true,"ledger_fresh_echo":true,"ledger_echo_proof":proof})),Err(c)=>std::process::exit(c)}}
 #[cfg(not(target_os="macos"))]
 {let _=(req,pause);std::process::exit(17);}
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, fs, sync::atomic::{AtomicU64, Ordering}};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Pause(PathBuf);
    impl Pause {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("bridge2-send-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::write(&p, "").unwrap();
            Self(p)
        }
    }
    impl Drop for Pause { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
    struct Fake {
        scans: VecDeque<(Duration, Result<Snapshot<u32>, i32>)>,
        clock: Instant, sets: usize, presses: usize, press_ok: bool,
        pressed_handles: Vec<u32>,
        events: Vec<&'static str>, force_err: Option<i32>,
        restore_match: bool, sig: i32, sig_on_wait: bool, sig_after_press: bool,
    }
    impl Fake {
        fn new(scans: Vec<Result<Snapshot<u32>, i32>>) -> Self {
            Self { scans: scans.into_iter().map(|s| (Duration::ZERO,s)).collect(),
                clock: Instant::now(), sets: 0, presses: 0, press_ok: true,
                pressed_handles: Vec::new(), events: Vec::new(),
                force_err: None, restore_match: true, sig: 0,
                sig_on_wait: false, sig_after_press: false }
        }
    }
    fn row(t: &str) -> Row { Row { role: "user".into(), text: t.into() } }
    fn data(draft: &str, rows: Vec<Row>) -> Snapshot<u32> {
        Snapshot { handle: 1, data: ScanData { session: "s".into(), busy: false,
            editors: 1, sends: 1, rows, draft: Some(draft.into()),
            send_label: Some("Send".into()), send_enabled: Some(true) } }
    }
    impl AxBackend for Fake {
        type Handle = u32;
        type RestoreGuard = ();
        fn force_restore(&mut self) -> Result<(), i32> {
            self.events.push("force_restore");
            match self.force_err { Some(c) => Err(c), None => Ok(()) }
        }
        fn restore_state(&mut self, _guard: ()) { self.events.push("restore_state"); }
        fn signal_exit(&self) -> i32 { self.sig }
        fn restore_window_matches(&self, _g: &(), _h: &u32) -> bool { self.restore_match }
        fn scan(&mut self) -> Result<Snapshot<u32>, i32> {
            self.events.push("scan");
            let (cost, result) = self.scans.pop_front().unwrap_or((Duration::ZERO, Err(12)));
            self.clock += cost; result
        }
        // Handle 2 = other window; 1 and 3 = same window,
        // different snapshot generations (fresh element proof).
        fn same_window(&self,a:&u32,b:&u32)->bool { a == b || (*a != 2 && *b != 2) }
        fn current_window(&self,_:&u32)->bool { true }
        fn set_value(&mut self,_:&u32,_:&str)->bool { self.events.push("set_value"); self.sets += 1; true }
        fn press(&mut self,h:&u32)->i32 { self.events.push("press"); self.presses += 1; self.pressed_handles.push(*h); if self.sig_after_press { self.sig = 15; } if self.press_ok { 0 } else { -25204 } }
        fn now(&self)->Instant { self.clock }
        fn wait(&mut self,d:Duration) { self.clock += d; if self.sig_on_wait { self.sig = 15; } }
    }
    #[test]
    fn ordinary_streaming_send_and_nudge_race() {
        let p = Pause::new();
        let assistant = |text: &str| Row { role: "assistant".into(), text: text.into() };
        let before = vec![row("hi"), assistant("part")];
        let rows = vec![row("hi"), assistant("partial")];
        let busy = |draft: &str| {
            let mut scan = data(draft, rows.clone());
            scan.data.busy = true;
            scan
        };
        let mut after = rows.clone();
        after.push(row("继续"));
        let mut s = Sender { backend: Fake::new(vec![
            Ok(busy("")), Ok(busy("继续")), Ok(busy("继续")), Ok(data("", after))
        ]), pause: p.0.clone() };
        assert_eq!(s.send_inner("继续", &before, "gpt:8", None), Ok("full_history"));
        assert_eq!((s.backend.sets, s.backend.presses), (1, 1));

        // The agent became busy after the nudge was written.
        let mut s = Sender { backend: Fake::new(vec![
            Ok(data("", rows.clone())), Ok(data("继续", rows.clone())), Ok(busy("继续"))
        ]), pause: p.0.clone() };
        assert_eq!(s.send_inner("继续", &rows, "nudge:gpt:8", None), Err(35));
        assert_eq!(s.backend.presses, 0);
        // A cancelled nudge must not strand its proven draft in the editor.
        let proof = ProofIn { session: "s".into(), message_id: "nudge:gpt:8".into(),
            fingerprint: body_fingerprint("继续"), stage: "readback".into(),
            pre_submit_users: vec!["hi".into()] };
        let mut cleanup = Sender { backend: Fake::new(vec![Ok(busy("继续")), Ok(busy(""))]),
            pause: p.0.clone() };
        assert_eq!(cleanup.clear_own_draft("继续", &rows, "nudge:gpt:8", Some(&proof)), Ok("cleared"));
        assert_eq!((cleanup.backend.sets, cleanup.backend.presses), (1, 0));
        let mut changed = busy("");
        changed.data.rows[0] = row("another conversation");
        let mut s = Sender { backend: Fake::new(vec![Ok(changed)]), pause: p.0.clone() };
        assert_eq!(s.send_message("msg", &before), Err(32));
        assert_eq!((s.backend.sets, s.backend.presses), (0, 0));
    }

    #[test]
    fn busy_draft_waits_for_real_send_and_resumes_without_rewrite() {
        let p = Pause::new();
        let pp = p.0.with_extension("proof");
        let before = vec![row("hi")];
        let busy = |draft: &str| {
            let mut scan = data(draft, before.clone());
            scan.data.busy = true;
            scan
        };
        let mut stop = busy("msg");
        stop.data.sends = 0;
        stop.data.send_label = Some("Stop".into());
        let mut first = Sender { backend: Fake::new(vec![Ok(busy("")), Ok(stop)]), pause: p.0.clone() };
        assert_eq!(first.send_inner_proof("msg", &before, "gpt:8", None, Some(&pp)), Err(35));
        assert_eq!((first.backend.sets, first.backend.presses), (1, 0));
        let proof: ProofIn = serde_json::from_str(&fs::read_to_string(&pp).unwrap()).unwrap();
        assert_eq!(proof.stage, "readback");
        let mut retry = Sender { backend: Fake::new(vec![
            Ok(busy("msg")), Ok(busy("msg")), Ok(busy("msg")),
            Ok(data("", vec![row("hi"), row("msg")]))
        ]), pause: p.0.clone() };
        assert_eq!(retry.send_inner_proof("msg", &before, "gpt:8", Some(&proof), Some(&pp)),
                   Ok("full_history"));
        assert_eq!((retry.backend.sets, retry.backend.presses), (0, 1));
        assert_eq!(read_proof_file(&pp, "gpt:8", None).unwrap().stage, "maybe_submitted");
        let _ = fs::remove_file(pp);
        for (label, enabled) in [("Stop", Some(true)), ("Send", Some(false)), ("Send", None)] {
            let mut last = busy("msg");
            last.data.send_label = Some(label.into());
            last.data.send_enabled = enabled;
            let mut s = Sender { backend: Fake::new(vec![
                Ok(busy("")), Ok(busy("msg")), Ok(last)
            ]), pause: p.0.clone() };
            assert_eq!(s.send_message("msg", &before), Err(35));
            assert_eq!(s.backend.presses, 0);
        }
    }

    #[test]
    fn g01_recovery_and_timeout() {
        let p = Pause::new();
        let before = vec![row("hi")];
        let after = vec![row("hi"), row("msg")];
        let mut switched = data("unrelated", vec![row("other")]); switched.handle=2;
        let mut busy = data("msg", before.clone()); busy.data.busy=true;
        busy.data.sends=0; // Stop only, no Send yet.
        let mut missing = data("msg", before.clone()); missing.data.sends=0;
        let f = Fake::new(vec![Ok(data("",before.clone())), Err(12), Ok(switched), Ok(busy), Ok(missing),
            Ok(data("msg",before.clone())), Ok(data("msg",before.clone())),
            Ok(data("",after.clone()))]);
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));

        for (idx,cost,sets,presses) in [(0,23,0,0),(1,9,1,0),(3,11,1,1)] {
            let expect = 16; // async maybe: exact scan unobserved at deadline
            let mut f=Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
            f.scans[idx].0=Duration::from_secs(cost);
            let mut s=Sender{backend:f,pause:p.0.clone()};
            assert_eq!(s.send_message("msg",&before),Err(expect));
            assert_eq!((s.backend.sets,s.backend.presses),(sets,presses));
        }
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16)); // async maybe
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
    }
    #[test]
    fn g05_cross_patrol_recovery() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Recovery: proven own draft, zero AXValue, one press, delivered.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(0,1));
        // Recovery prepress timeout again: still 35, still zero AXValue.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Err(35));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Session mismatch / wrong id / edited draft: protected, no touch.
        let mut other=data("msg",before.clone()); other.data.session="x".into();
        let mut s=Sender{backend:Fake::new(vec![Ok(other)]),pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:8",Some(&proof)),Err(34));
        let mut s=Sender{backend:Fake::new(vec![Ok(data("edited",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Same-text user draft WITHOUT proof: protected 34, zero press
        // even though later scans would show delivery.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
    }
    #[test]
    fn g02_draft_history_and_echo_safety() {
        let p=Pause::new(); let before=vec![row("hi")];
        // foreign draft protected
        let mut s=Sender{backend:Fake::new(vec![Ok(data("foreign",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Same-text draft WITHOUT recover_proof: protected, zero press.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Edited readback: mismatch Err16, zero press.
        // (Changed history + exact draft proceeds: g12.)
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("edited",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        let old=vec![row("msg"),row("hi")]; let shifted=vec![row("hi"),row("msg")];
        assert!(!unique_tail(&old,&old,&shifted,"msg"));
        let extra=vec![row("hi"),row("msg"),row("msg")];
        assert!(!unique_tail(&before,&before,&extra,"msg"));
        let mut f=Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]);
        f.press_ok=false;
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
    }
    #[test]
    fn g03_single_press_and_submit_not_taken() {
        let p=Pause::new(); let before=vec![row("hi")];
        // Press no-op, draft intact through the deadline:
        // exactly ONE press (no re-press), Err35.
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,1);
        // Draft cleared, no echo -> Unknown 16, still one press.
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("",before.clone()))));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,1);
    }
    #[test]
    fn g09_no_focus_or_minimized_gate() {
        let p=Pause::new(); let before=vec![row("hi")];
        let after=vec![row("hi"),row("msg")];
        // Restore10: no AXFocused / AXMinimized read at all --
        // the single AXPress proceeds on same window/session +
        // exact draft alone (minimized/unknown cannot veto);
        // echo confirmation still required.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",after.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
        // Foreign draft still never touched.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("foreign",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Nudge remains idle-only.
        let mut busy=data("",before.clone()); busy.data.busy=true;
        let mut s=Sender{backend:Fake::new(vec![Ok(busy)]),pause:p.0.clone()};
        assert_eq!(s.send_inner("继续",&before,"nudge:gpt:7",None),Err(12));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Recovery with proof: zero AXValue, single press.
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",after.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(0,1));
    }
    #[test]
    fn g11_minimized_transient_empty_readback() {
        let p=Pause::new(); let before=vec![row("hi")];
        let after=vec![row("hi"),row("msg")];
        // Minimized AXValue commit lag: placeholder/empty drafts
        // first, exact draft later -> direct press, delivered.
        let f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("\n",before.clone())),Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
        // Never commits: async maybe Err16, zero press.
        let f=Fake::new(vec![Ok(data("",before.clone()))]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,0);
        // Non-empty different draft still mismatch Unknown.
        let f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("edited",before.clone()))]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,0);
    }
    #[test]
    fn g14_async_maybe_proof() {
        let p=Pause::new(); let before=vec![row("hi")];
        let mk=||std::env::temp_dir().join(format!("bridge2-proof-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        // A late AX write never authorizes a second write or a second press.
        let pp=mk();
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,Some(&pp)),Err(16));
        assert_eq!(s.backend.presses,0);
        let raw=fs::read_to_string(&pp).unwrap();
        let proof: ProofIn = serde_json::from_str(&raw).unwrap();
        assert_eq!(proof.stage, "write_pending");
        let invoke = |draft: &str, history: Vec<Row>| {
            let mut s=Sender{backend:Fake::new(vec![
                Ok(data(draft,history)), Ok(data("msg",before.clone())),
                Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))
            ]),pause:p.0.clone()};
            let result=s.send_inner_proof("msg",&before,"gpt:9",Some(&proof),Some(&pp));
            assert_eq!(s.backend.sets,0);
            (result,s.backend.presses)
        };
        assert_eq!(invoke("",before.clone()),(Err(34),0));
        assert_eq!(invoke("edited",before.clone()),(Err(34),0));
        assert_eq!(invoke("msg",vec![row("hi"),row("msg")]),(Err(34),0));
        assert_eq!(fs::read_to_string(&pp).unwrap(),raw);
        // AX exposes a longer window than the original patrol baseline.
        let full = vec![row("earlier"),row("hi")];
        let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        v["pre_submit_users"] = json!(["earlier","hi"]);
        fs::write(&pp,v.to_string()).unwrap();
        let extended: ProofIn = serde_json::from_value(v).unwrap();
        let mut a = data("msg",full.clone());
        a.data.send_enabled = Some(false);
        let mut test=Sender{backend:Fake::new(vec![Ok(data("msg",full.clone())),
            Ok(data("msg",full.clone())),Ok(a)]),pause:p.0.clone()};
        assert_eq!(test.send_inner_proof("msg",&before,"gpt:9",Some(&extended),Some(&pp)),Err(35));
        assert_eq!((test.backend.sets,test.backend.presses),(0,0));
        assert_eq!(read_proof_file(&pp,"gpt:9",None).unwrap().stage,"write_pending");
        let mut outcome = full.clone();
        outcome.push(row("msg"));
        let mut retry=Sender{backend:Fake::new(vec![Ok(data("msg",full.clone())),
            Ok(data("msg",full.clone())),Ok(data("msg",full)),Ok(data("",outcome))]),
            pause:p.0.clone()};
        assert_eq!(retry.send_inner_proof("msg",&before,"gpt:9",Some(&extended),Some(&pp)),
            Ok("full_history"));
        assert_eq!((retry.backend.sets,retry.backend.presses),(0,1));
        assert_eq!(read_proof_file(&pp,"gpt:9",None).unwrap().stage,"maybe_submitted");
        let mut stale=Sender{backend:Fake::new(vec![Ok(data("msg",vec![row("earlier"),row("hi")]))]),
            pause:p.0.clone()};
        assert_eq!(stale.send_inner_proof("msg",&before,"gpt:9",Some(&extended),Some(&pp)),Err(34));
        assert_eq!((stale.backend.sets,stale.backend.presses),(0,0));
        let _=fs::remove_file(&pp);
        // Edited mismatch: retain only the pending intent.
        let pp=mk();
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("edited",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,Some(&pp)),Err(16));
        assert!(fs::read_to_string(&pp).unwrap().contains("write_pending"));
        // Mismatch with echo risen: async maybe proof.
        let pp=mk();
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("edited",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,Some(&pp)),Err(16));
        assert!(fs::read_to_string(&pp).unwrap().contains("async_write"));
        let _=fs::remove_file(&pp);
    }
    #[test]
    fn g12_history_changed_proceeds_and_exact_only() {
        let p=Pause::new(); let before=vec![row("hi")];
        // Restore10: history changed in prepress (new user turn)
        // + exact own draft + same session/window: NOT a veto.
        // Proof persisted before the single press (maybe_submitted,
        // evidence = real pre-submit users incl. the new turn);
        // delivery confirm unchanged, so an echo that confirm
        // cannot uniquely attribute stays Err16 Unknown.
        let proof_path=std::env::temp_dir().join(format!(
            "bridge2-proof-{}-{}",std::process::id(),
            NEXT.fetch_add(1,Ordering::Relaxed)));
        let changed=vec![row("hi"),row("other")];
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",before.clone())),Ok(data("msg",changed.clone())),
            Ok(data("msg",changed.clone())),
            Ok(data("",vec![row("hi"),row("other"),row("msg")]))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,
            Some(&proof_path)),Err(16));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
        let raw=fs::read_to_string(&proof_path).unwrap();
        assert!(raw.contains("\"stage\":\"maybe_submitted\""));
        assert!(raw.contains("\"message_id\":\"gpt:9\""));
        assert!(raw.contains("\"pre_submit_users\":[\"hi\",\"other\"]"));
        let _=fs::remove_file(&proof_path);
        // History slid (old turn dropped) + exact draft: press
        // proceeds and unchanged confirm still proves delivery.
        let initial=vec![row("older"),row("hi")];
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",initial)),Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),
            Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!(s.backend.presses,1);
        // Echo already rose in prepress + exact draft: pressing
        // could duplicate, so this alone still vetoes: proof
        // persisted readback, Err16, zero press.
        let proof_path=std::env::temp_dir().join(format!(
            "bridge2-proof-{}-{}",std::process::id(),
            NEXT.fetch_add(1,Ordering::Relaxed)));
        let echoed=vec![row("hi"),row("msg")];
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",before.clone())),Ok(data("msg",echoed))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,
            Some(&proof_path)),Err(16));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        let raw=fs::read_to_string(&proof_path).unwrap();
        assert!(raw.contains("\"stage\":\"readback\""));
        let _=fs::remove_file(&proof_path);
        // Murphy ruling: maybe_submitted own draft recovery-presses once.
        let proof=ProofIn{session:"s".into(),message_id:"gpt:9".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"maybe_submitted".into()};
        let proof_path=std::env::temp_dir().join(format!(
            "bridge2-proof-{}-{}",std::process::id(),
            NEXT.fetch_add(1,Ordering::Relaxed)));
        assert!(write_proof_stage(&proof_path,"s","gpt:9","msg",
            "maybe_submitted",&["hi"],true));
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),
            Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",Some(&proof),
            Some(&proof_path)),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(0,1));
        // Repeat recovery: marker blocks second press, sets stay 0.
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),
            Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",Some(&proof),
            Some(&proof_path)),Err(16));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Backlog continues: next normal message sends after recovery.
        let after=vec![row("hi"),row("msg")];
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",after.clone())),Ok(data("next",after.clone())),
            Ok(data("next",after.clone())),
            Ok(data("",vec![row("hi"),row("msg"),row("next")]))]),pause:p.0.clone()};
        assert_eq!(s.send_message("next",&after),Ok("full_history"));
        let _=fs::remove_file(&proof_path);
        let _=fs::remove_file(proof_path.with_extension("recovery-press"));
        // Trim-only readback never authorizes press.
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",before.clone())),Ok(data("msg\n",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,0);
        // Foreign/manual same-text draft: 34, zero touch.
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("msg",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
    }
    #[test]
    fn g04_stale_obs_after_single_press() {
        let p=Pause::new(); let before=vec![row("hi")];
        // Stale: intact obs then scan errors until deadline ->
        // Unknown 16, not 35; exactly one press.
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..30).map(|_|Err(12)));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,1);
        // Invalid window obs after intact voids freshness -> 16.
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone()))];
        for _ in 0..30 { let mut x=data("msg",before.clone()); x.handle=2; scans.push(Ok(x)); }
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,1);
    }
    #[test]
    fn g07_clear_own_draft_then_next_sends() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Exhausted own draft: cleared, zero press.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Ok("cleared"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        // Next message then sends normally on the empty draft.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("next",before.clone())),Ok(data("next",before.clone())),
            Ok(data("",vec![row("hi"),row("next")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner("next",&before,"gpt:8",None),Ok("full_history"));
        // Already empty + proof: safe, zero touch.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Ok("already_clear"));
        assert_eq!(s.backend.sets,0);
        // Foreign/edited draft or no proof: protected, zero touch.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("user text",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!(s.backend.sets,0);
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",None),Err(34));
        assert_eq!(s.backend.sets,0);
        // Echo already in history: never clear (may be delivered).
        let echoed=vec![row("hi"),row("msg")];
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",echoed))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!(s.backend.sets,0);
    }
    #[test]
    fn g08_clear_busy_and_read_failure() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Busy does not prevent verified disposal of our own unsent draft.
        let mut busy=data("msg",before.clone()); busy.data.busy=true;
        let mut empty=data("",before.clone()); empty.data.busy=true;
        let mut s=Sender{backend:Fake::new(vec![Ok(busy),Ok(empty)]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Ok("cleared"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        // Read failure: scan error propagates, zero touch.
        let mut s=Sender{backend:Fake::new(vec![Err(12)]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(12));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        let mut edited=data("edited",before.clone()); edited.data.busy=true;
        let mut s=Sender{backend:Fake::new(vec![Ok(edited)]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
    }
    #[test]
    fn g10_recovery_history_drift() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        let drifted=vec![row("later"),row("reply")];
        // Runtime's prior scan may be obsolete by the time the worker starts.
        for rows in [drifted.clone(), vec![row("hi"),row("B")], vec![]] {
            let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",rows.clone())),
                Ok(data("msg",rows))]),pause:p.0.clone()};
            assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Err(34));
            assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        }
        // A unique retained suffix remains usable after an old turn slides out.
        let longer=vec![row("older"),row("hi")];
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
            pause:p.0.clone()};
        assert!(s.send_inner("msg",&longer,"gpt:7",Some(&proof)).is_ok());
        assert_eq!((s.backend.sets,s.backend.presses),(0,1));
        // Echo already present + exact draft: never press.
        let echoed=vec![row("later"),row("msg")];
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",echoed))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Normal send keeps suffix guard.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",drifted.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(32));
        // Clear: empty draft + drift/echo = already_clear, zero touch.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",drifted.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),
            Ok("already_clear"));
        assert_eq!(s.backend.sets,0);
        // Clear: exact draft + drifted/no-anchor history: zero
        // clear (same anchor check as press), draft retained.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",drifted.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),
            Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Same-session new user B after before=[hi]: zero clear.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",
            vec![row("hi"),row("B")]))]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),
            Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
    }
    #[test]
    fn g06_proof_file() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof_path=PathBuf::from(format!("{}.proof",p.0.display()));
        let _=fs::remove_file(&proof_path);
        // Foreign draft: protected 34, proof file never written.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("foreign",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&proof_path)),Err(34));
        assert!(!proof_path.exists());
        // Readback mismatch after AXValue: write_pending proof retained.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("edited",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&proof_path)),Err(16));
        assert!(fs::read_to_string(&proof_path).unwrap().contains("write_pending"));
        // Own write + exact readback: proof persisted, then delivered.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&proof_path)),Ok("full_history"));
        let raw=fs::read_to_string(&proof_path).unwrap();
        assert!(raw.contains("\"session\":\"s\""));
        assert!(raw.contains("\"message_id\":\"gpt:7\""));
        assert!(raw.contains(&body_fingerprint("msg")));
        assert!(raw.contains("\"wrote\":true"));
        assert!(raw.contains("\"readback\":true"));
        let _=fs::remove_file(&proof_path);
        // Persist failure (missing dir): zero write/press, Err17.
        let bad=PathBuf::from(format!("{}.no-dir/proof.json",p.0.display()));
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&bad)),Err(17));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // 8137241898: intact obs after presses + busy errors is
        // NOT re-marked fresh: Err16 Unknown; ownership comes
        // only from the persisted proof file (adapter/runtime).
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..5).map(|_|Ok(data("msg",before.clone()))));
        scans.extend((0..13).map(|_|Err(12)));
        scans.push(Ok(data("msg",before.clone())));
        scans.extend((0..3).map(|_|Err(12)));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,1);
    }
    #[test]
    fn g13_fresh_press_element_and_code() {
        let p=Pause::new(); let before=vec![row("hi")];
        let after=vec![row("hi"),row("msg")];
        // Fresh scan generation 3 (same window) is pressed,
        // never the prepress generation 1 element.
        let mut fresh=data("msg",before.clone()); fresh.handle=3;
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(fresh),
            Ok(data("",after.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!(s.backend.pressed_handles,vec![3]);
        // Fresh scan mismatch (draft changed): zero press, Err35.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("edited",before.clone()))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,0);
        // Fresh scan failure: zero press, Err35, proof retained.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Err(12)]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,0);
        // AXPress error code alone never confirms delivery:
        // press_ok=false still needs echo (g02), and intact
        // draft at deadline stays Err35 after the single press.
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut f=Fake::new(scans); f.press_ok=false;
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,1);
    }


    #[test]
    fn force_restore_call_order_and_restore_all_exits() {
        let p = Pause::new();
        let before = vec![row("hi")];
        let after = vec![row("hi"), row("msg")];
        // Success: force -> scan -> write -> rescan -> press -> echo -> restore.
        let f = Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())), Ok(data("msg",before.clone())),
            Ok(data("",after.clone()))]);
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!(s.backend.events.first(),Some(&"force_restore"));
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        let pos = |e:&str| s.backend.events.iter().position(|x| *x==e).unwrap();
        assert!(pos("force_restore") < pos("set_value"));
        assert!(pos("set_value") < pos("press"));
        assert!(pos("press") < pos("restore_state"));
        assert_eq!(s.backend.events.iter().filter(|e| **e=="press").count(),1);
        // Early return after activation (foreign draft): restore still runs, zero write/press.
        let mut s = Sender{backend:Fake::new(vec![Ok(data("foreign",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!(s.backend.events,vec!["force_restore","scan","restore_state"]);
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Busy nudge early return: restore runs.
        let mut busy = data("",before.clone()); busy.data.busy = true;
        let mut s = Sender{backend:Fake::new(vec![Ok(busy)]),pause:p.0.clone()};
        assert_eq!(s.send_inner("继续",&before,"nudge:gpt:7",None),Err(12));
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        // Prepress timeout: restore runs, zero press.
        let mut s = Sender{backend:Fake::new(vec![Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert!(s.send_message("msg",&before).is_err());
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        assert_eq!(s.backend.presses,0);
        // force_restore failure: no scan/write/press, no restore_state.
        let mut f = Fake::new(vec![Ok(data("",before.clone()))]);
        f.force_err = Some(24);
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(24));
        assert_eq!(s.backend.events,vec!["force_restore"]);
        // Window identity changed after activation: refuse, restore, zero touch.
        let mut f = Fake::new(vec![Ok(data("",before.clone()))]);
        f.restore_match = false;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!(s.backend.events,vec!["force_restore","scan","restore_state"]);
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Malformed request: never activates the window.
        let mut s = Sender{backend:Fake::new(vec![]),pause:p.0.clone()};
        assert_eq!(s.send_message("",&before),Err(31));
        assert!(s.backend.events.is_empty());
    }
    #[test]
    fn clear_draft_requires_restored_window_match() {
        let p = Pause::new();
        let before = vec![row("hi")];
        let proof = ProofIn { session: "s".into(), message_id: "gpt:7".into(),
            fingerprint: body_fingerprint("msg"), stage: "readback".into(), pre_submit_users: vec![] };
        // Scan is a different window than the force-restored original:
        // refuse, zero clear/write/press, restore_state still runs.
        let mut f = Fake::new(vec![Ok(data("msg", before.clone()))]);
        f.restore_match = false;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(34));
        assert_eq!(s.backend.events,vec!["force_restore","scan","restore_state"]);
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
    }
    #[test]
    fn signal_flag_restores_in_normal_context() {
        // Handler only sets a flag (ax.m); every case below must
        // restore via restore_state in normal context, exit 143.
        let p = Pause::new();
        let before = vec![row("hi")];
        let after = vec![row("hi"), row("msg")];
        // Signal during force_restore pump, handle returned:
        // restore immediately, zero scan/write/press.
        let mut f = Fake::new(vec![Ok(data("",before.clone()))]); f.sig = 15;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(143));
        assert_eq!(s.backend.events,vec!["force_restore","restore_state"]);
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Signal during pump, ax.m rolled back + NULL handle:
        // 143, no scan, no double restore.
        let mut f = Fake::new(vec![Ok(data("",before.clone()))]);
        f.sig = 15; f.force_err = Some(24);
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(143));
        assert_eq!(s.backend.events,vec!["force_restore"]);
        // Signal during prepress wait (parent timeout): abort
        // before press, restore runs, single write already done.
        let mut f = Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone()))]);
        f.sig_on_wait = true;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(143));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        // Signal just after the single press: no fabricated
        // delivery, restore runs, exactly one press.
        let mut f = Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())), Ok(data("msg",before.clone())),
            Ok(data("",after.clone()))]);
        f.sig_after_press = true;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(143));
        assert_eq!(s.backend.presses,1);
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
    }
    #[test]
    fn signal_proof_stage_before_and_after_press() {
        // Durable proof stage must match whether the press
        // actually happened when a signal interrupts.
        let p = Pause::new();
        let before = vec![row("hi")];
        let after = vec![row("hi"), row("msg")];
        let proof_path = PathBuf::from(format!("{}.proof", p.0.display()));
        let _ = fs::remove_file(&proof_path);
        // Interrupt BEFORE press: signal during prepress wait,
        // three valid scans (initial/prepress/fresh) reach the
        // maybe_submitted boundary. writes=1, presses=0, and
        // the persisted stage must stay readback, never
        // maybe_submitted.
        let mut f = Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())), Ok(data("msg",before.clone()))]);
        f.sig_on_wait = true;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,
            Some(&proof_path)),Err(143));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        assert_eq!(read_proof_file(&proof_path,"gpt:7",None)
            .unwrap().stage,"readback");
        let _ = fs::remove_file(&proof_path);
        // Interrupt AFTER press: exactly one press happened, so
        // the persisted stage must be maybe_submitted (reconcile
        // only, never zero-press), exit still 143.
        let mut f = Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())), Ok(data("msg",before.clone())),
            Ok(data("",after.clone()))]);
        f.sig_after_press = true;
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,
            Some(&proof_path)),Err(143));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
        assert_eq!(s.backend.events.last(),Some(&"restore_state"));
        assert_eq!(read_proof_file(&proof_path,"gpt:7",None)
            .unwrap().stage,"maybe_submitted");
        let _ = fs::remove_file(&proof_path);
    }
    #[test]
    fn fr3_refuse_reason_classification() {
        let f = Fake::new(vec![]);
        assert_eq!(f.refuse_reason(1,1,false,0,true),0);
        assert_eq!(f.refuse_reason(1,1,true,0,true),1);
        assert_eq!(f.refuse_reason(1,1,false,1,true),2);
        assert_eq!(f.refuse_reason(1,1,false,2,true),3);
        assert_eq!(f.refuse_reason(0,1,false,0,true),4);
        assert_eq!(f.refuse_reason(1,0,false,0,true),5);
        assert_eq!(f.refuse_reason(1,1,false,0,false),6);
        assert_eq!(refuse_name(7),"window_lost");
        assert_eq!(refuse_name(8),"session_mismatch");
    }
}
