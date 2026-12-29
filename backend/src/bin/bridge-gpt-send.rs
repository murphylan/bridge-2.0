//! Bridge 2.0 GPT sender: bounded worker, 8s prepress rescan recovery (3.9.6).
use bridge_backend::gpt_adapter::{body_fingerprint, confirm_delivery, history_continuous, submit_not_taken_receipt, Turn as Row};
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
struct ScanData { session: String, busy: bool, editors: usize, sends: usize, rows: Vec<Row>, draft: Option<String> }
struct Snapshot<H> { handle: H, data: ScanData }
trait AxBackend {
    type Handle;
    fn scan(&mut self) -> Result<Snapshot<Self::Handle>, i32>;
    fn same_window(&self, a: &Self::Handle, b: &Self::Handle) -> bool;
    fn current_window(&self, a: &Self::Handle) -> bool;
    fn set_value(&mut self, a: &Self::Handle, body: &str) -> bool;
    fn press(&mut self, a: &Self::Handle) -> bool;
    fn focus(&mut self, a: &Self::Handle) -> bool;
    /// 0115: AXMinimized of the snapshot's own target window.
    /// Some(true)=confirmed minimized, Some(false)=confirmed
    /// normal, None=unknown (never press/focus on unknown).
    fn minimized(&self, a: &Self::Handle) -> Option<bool>;
    fn now(&self) -> Instant { Instant::now() }
    fn wait(&mut self, d: Duration) { std::thread::sleep(d); }
}
fn strip(s: &str) -> &str { s.trim() }
fn echo_count(rows: &[Row], m: &str) -> usize {
    rows.iter().filter(|r| r.role == "user" && strip(&r.text) == strip(m)).count()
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
    *last == m && !retained.is_empty() && before.ends_with(retained)
        && before.windows(retained.len()).filter(|w| *w == retained).count() == 1
        && echo_count(obs, m) == echo_count(prepress, m) + 1
}
/// 0115A §3.12A2: exit34 keeps code, structured reason only
/// (no body): proof_mismatch|foreign_draft|window_changed|
/// echo_suspected|draft_empty|unreadable.
fn draft_blocked(reason: &str) -> i32 {
    println!("{}", json!({"kind":"draft_blocked","reason":reason}));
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
/// 0115: atomically persist ownership proof (tmp + rename). Called
/// ONLY after own AXValue (or verified recover draft) and the
/// prepress loop break: same session/window, exact draft readback,
/// history unchanged, editors=sends=1, not busy. Never before write.
fn write_proof_file(path: &Path, session: &str, message_id: &str,
                    message: &str, evidence: &[&str]) -> bool {
    write_proof_stage(path, session, message_id, message, "readback", evidence)
}
/// 0115A §3.12A1: credential binds session+intent(message_id=
/// direction:seq)+body fingerprint+stage. Stage readback is
/// persisted on exact readback BEFORE history_changed is
/// returned; maybe_submitted is persisted before first press so
/// a crash never asserts zero-press from a readback credential.
fn write_proof_stage(path: &Path, session: &str, message_id: &str,
                    message: &str, stage: &str, evidence: &[&str]) -> bool {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    // PR90 rework: persist the REAL last pre-submit user sequence
    // (initial scan users; prepress loop proved them unchanged
    // before any press). Empty evidence never authorizes the
    // unique-tail fallback downstream.
    let body = json!({"session":session,"message_id":message_id,
        "fingerprint":body_fingerprint(message),"stage":stage,
        "pre_submit_users":evidence,
        "wrote":true,"readback":true}).to_string();
    let ok = (|| -> io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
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
struct Sender<B> { backend: B, pause: PathBuf }
impl<B: AxBackend> Sender<B> {
    /// 0115 (8137092198) exhausted-retry disposal: clear ONLY a draft proven
    /// ours by persisted proof (session+id+fingerprint) with fresh
    /// scan evidence: exact draft, history ends with before, echo
    /// unchanged, not busy, editors=1, current window. Already-empty
    /// draft with matching proof/history is safe (next message can
    /// send). Foreign/edited/busy draft: Err34/12, zero touch.
    /// After AXValue("") a fresh rescan must prove draft empty,
    /// same session/window, history+echo unchanged; else Err16.
    /// Never focus/press: disposal can never submit anything.
    fn clear_own_draft(&mut self, message: &str, before: &[Row],
                       message_id: &str, recover: Option<&ProofIn>)
                       -> Result<&'static str, i32> {
        let Some(p) = recover else { return Err(draft_blocked("proof_mismatch")); };
        if !self.pause.is_absolute() || !self.pause.is_file() { return Err(17); }
        if p.message_id != message_id || p.stage != "readback"
            || p.fingerprint != body_fingerprint(message) { return Err(draft_blocked("proof_mismatch")); }
        let initial = self.backend.scan()?;
        let s = &initial.data;
        if s.session != p.session || s.editors != 1 { return Err(draft_blocked("window_changed")); }
        if s.busy { return Err(12); }
        let draft = s.draft.as_deref().ok_or(33)?;
        if !self.backend.current_window(&initial.handle) { return Err(draft_blocked("window_changed")); }
        // Already empty: nothing to submit or clear, whatever the
        // history drift/echo (delivered or manually sent). Caller
        // Parks and releases the head; never press here.
        if strip(draft).is_empty() { return Ok("already_clear"); }
        if draft != message { return Err(draft_blocked("foreign_draft")); }
        // Exact own draft, but echo already in history beyond
        // before: may be delivered, never clear. History suffix
        // itself is not required (last-5 window slides).
        if echo_count(&s.rows, message) > echo_count(before, message) {
            return Err(draft_blocked("echo_suspected"));
        }
        // Same fresh-scan anchor check as re-press: current user
        // texts must be the unique continuous suffix of before's,
        // both sides anchored. Same-session new user input B,
        // no overlap, ambiguity, or anchorless history: zero clear.
        if !history_continuous(before, &s.rows) {
            return Err(draft_blocked("window_changed"));
        }
        if !self.pause.is_file() { return Err(17); }
        if !self.backend.set_value(&initial.handle, "") { return Err(16); }
        let next = self.backend.scan().map_err(|_| 16)?;
        let n = &next.data;
        if !self.backend.same_window(&initial.handle, &next.handle)
            || n.session != p.session || n.busy || n.editors != 1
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
    fn send_inner_proof(&mut self, message: &str, before: &[Row],
                        message_id: &str, recover: Option<&ProofIn>,
                        proof_file: Option<&Path>)
                        -> Result<&'static str, i32> {
        let total = self.backend.now() + Duration::from_secs(22);
        if strip(message).is_empty() || before.is_empty()
            || before.iter().any(|r| !matches!(r.role.as_str(), "user" | "assistant") || strip(&r.text).is_empty()) {
            return Err(31);
        }
        if !self.pause.is_absolute() || !self.pause.is_file() { return Err(17); }
        let initial = self.backend.scan()?;
        let s = &initial.data;
        if s.session.is_empty() { return Err(32); }
        if s.busy { return Err(12); }
        if s.editors != 1 { return Err(30); }
        let draft = s.draft.as_deref().ok_or(33)?;
        // Own-draft resume: exact match is provably our unsubmitted body.
        // Foreign draft is never touched.
        let resume = draft == message;
        if let Some(p) = recover {
            // Ownership = persisted proof bound to session+id+body;
            // exact draft text alone never suffices.
            if p.session != s.session || p.message_id != message_id
                || p.stage != "readback"
                || p.fingerprint != body_fingerprint(message) || !resume {
                return Err(draft_blocked("proof_mismatch"));
            }
        }
        // No recover_proof: ANY non-empty draft is protected,
        // including same-text (could be the user's own draft).
        // Same text alone never authorizes AXPress.
        if recover.is_none() && !strip(draft).is_empty() { return Err(draft_blocked("foreign_draft")); }
        // Recheck after the Runtime-to-worker handoff, even for a matching draft.
        if recover.is_some() && !history_continuous(before, &s.rows) {
            return Err(draft_blocked("window_changed"));
        }
        if recover.is_some()
            && echo_count(&s.rows, message) > echo_count(before, message) {
            return Err(draft_blocked("echo_suspected"));
        }
        if (recover.is_none() && !s.rows.ends_with(before))
            || !self.backend.current_window(&initial.handle) {
            return Err(32);
        }
        if !self.pause.is_file() { return Err(17); }
        if self.backend.now() >= total {
            return Err(prepress_recoverable("prepress_timeout",
                recover.is_some(), recover.is_some(), &s.session, message_id, message));
        }
        let prepress_deadline = std::cmp::min(self.backend.now() + Duration::from_secs(8), total);
        // recover=true: draft already proven ours; NEVER AXValue again.
        let own_write = strip(draft).is_empty() && recover.is_none();
        if own_write && !self.backend.set_value(&initial.handle, message) { return Err(postwrite("input_failed")); }
        let mut eligible = recover.is_some(); // exact recover draft proven; own_write until exact readback observed

        let next = loop {
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let remaining = prepress_deadline.saturating_duration_since(self.backend.now());
            if remaining.is_zero() { return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            self.backend.wait(STEP.min(remaining));
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            if self.backend.now() >= prepress_deadline { return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            let result = self.backend.scan();
            if self.backend.now() >= prepress_deadline { return Err(prepress_recoverable("prepress_timeout", eligible, own_write || recover.is_some(), &s.session, message_id, message)); }
            if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
            let Ok(next) = result else { continue; };
            let n = &next.data;
            if !self.backend.same_window(&initial.handle, &next.handle) || n.session != s.session {
                continue; // temporary switch: never act outside original window/session
            }
            if n.editors == 1 && n.draft.as_deref() == Some(message)
                && self.backend.current_window(&next.handle) { eligible = true; }
            if user_texts(&n.rows) != user_texts(&s.rows) {
                // 0115A §3.12A1/A3: judge evidence first. Exact
                // own readback in same window/session persists
                // the credential BEFORE history_changed returns,
                // so Runtime reconciles (fresh echo vs original
                // before) or recovers the proven draft instead
                // of Unknown/Parked with an orphan draft. No
                // press, no clear, no before overwrite here.
                if eligible && n.editors == 1
                    && n.draft.as_deref() == Some(message) {
                    if let Some(path) = proof_file {
                        if !write_proof_file(path, &s.session,
                                             message_id, message,
                                             &user_texts(&s.rows)) {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
                return Err(postwrite("history_changed"));
            }
            // Minimized: AXValue commits asynchronously; early
            // readback may still show empty/placeholder ("\n")
            // draft. That is transient, not mismatch: keep
            // rescanning until prepress deadline (then Err35
            // zero-press recoverable, proof path retained).
            // Only a non-empty different draft is mismatch.
            // 0115A: trim equality never authorizes press/clear;
            // only byte-exact readback breaks the loop.
            if n.draft.as_deref().is_some_and(|d| !strip(d).is_empty() && d != message) {
                return Err(postwrite("readback_mismatch"));
            }
            if !n.busy && n.editors == 1 && n.sends == 1
                && n.draft.as_deref() == Some(message)
                && self.backend.current_window(&next.handle) {
                break next;
            }
        };
        // 0115: readback proven above; persist proof BEFORE any
        // focus/press. Persist failure: zero press, Err35
        // submit_not_taken (fresh intact draft, provably unsubmitted).
        if eligible {
            if let Some(path) = proof_file {
                if !write_proof_file(path, &s.session, message_id, message,
                                     &user_texts(&s.rows)) {
                    return Err(submit_not_taken(0, eligible, &s.session,
                                                message_id, message));
                }
            }
        }
        if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
        if !self.backend.current_window(&next.handle) { return Err(prepress_recoverable("window_changed", eligible, true, &s.session, message_id, message)); }
        if self.backend.now() >= prepress_deadline { return Err(prepress_recoverable("prepress_timeout", eligible, true, &s.session, message_id, message)); }
        let echo_deadline = std::cmp::min(self.backend.now() + Duration::from_secs(10), total);
        let n = &next.data;
        let base_echo = echo_count(&n.rows, message);
        let mut presses = 0usize;
        let mut pressed = false;
        let mut last_press: Option<Instant> = None;
        let mut last_attempt: Option<Instant> = None;
        // Err35 requires a valid observation AFTER the last press, still
        // fresh at decision time; any error/invalid/discarded scan voids it.
        let mut fresh_intact_at: Option<Instant> = None;
        loop {
            if presses == 0 {
                // 0115/PR68: only confirmed AXMinimized=true on this
                // same target window bypasses AXFocused (direct
                // AXPress, window stays minimized). Confirmed normal
                // keeps the focus gate. Unknown: zero focus/press,
                // Err35 wait (proof retained, retry next patrol).
                // Prepress scan just proved draft intact, so provably
                // unsubmitted in every non-press branch.
                let minimized = self.backend.minimized(&next.handle);
                eprintln!("sender prepress minimized={minimized:?} press_no=1 message_id={message_id}");
                match minimized {
                    Some(true) => {}
                    Some(false) => {
                        if !self.backend.focus(&next.handle) {
                            return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
                        }
                    }
                    None => {
                        return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
                    }
                }
                if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
                if !self.backend.current_window(&next.handle)
                    || self.backend.now() >= echo_deadline {
                    return Err(submit_not_taken(0, eligible, &s.session, message_id, message));
                }
                // Persist maybe_submitted immediately before
                // first press; failure = zero press Err35.
                if eligible {
                    if let Some(path) = proof_file {
                        if !write_proof_stage(path, &s.session, message_id,
                                              message, "maybe_submitted",
                                              &user_texts(&s.rows)) {
                            return Err(submit_not_taken(0, eligible, &s.session,
                                                        message_id, message));
                        }
                    }
                }
                eprintln!("sender press minimized={minimized:?} press_no=1 message_id={message_id}");
                pressed = self.backend.press(&next.handle);
                presses += 1;
                last_press = Some(self.backend.now());
                last_attempt = last_press;
            }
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
            let own_draft_intact = obs.data.draft.as_deref() == Some(message)
                && echo_count(rows, message) == base_echo
                && user_texts(rows) == user_texts(&n.rows);
            fresh_intact_at = if own_draft_intact
                && last_press.is_some_and(|t| self.backend.now() >= t) {
                Some(self.backend.now())
            } else { None };
            if echo_count(rows, message) == base_echo + 1 {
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
            // Bounded re-press only while provably unsubmitted.
            if own_draft_intact && !obs.data.busy && obs.data.editors == 1 && obs.data.sends == 1
                && presses < 3
                && last_attempt.is_some_and(|t| self.backend.now() >= t + Duration::from_secs(1)) {
                last_attempt = Some(self.backend.now());
                // Same minimized policy on re-press: confirmed
                // minimized presses directly, confirmed normal must
                // focus first, unknown/focus-failure never clicks;
                // keep observing for Err35/echo (bounded wait).
                let minimized = self.backend.minimized(&obs.handle);
                eprintln!("sender prepress minimized={minimized:?} press_no={} message_id={message_id}", presses + 1);
                let gate_ok = match minimized {
                    Some(true) => true,
                    Some(false) => self.backend.focus(&obs.handle),
                    None => false,
                };
                if gate_ok {
                    if !self.pause.is_file() { return Err(postwrite("pause_lost")); }
                    if !self.backend.current_window(&obs.handle)
                        || self.backend.now() >= echo_deadline {
                        fresh_intact_at = None;
                        break;
                    }
                    eprintln!("sender press minimized={minimized:?} press_no={} message_id={message_id}", presses + 1);
                    pressed = self.backend.press(&obs.handle) || pressed;
                    presses += 1;
                    last_press = Some(self.backend.now());
                    fresh_intact_at = None; // void pre-press observation
                }
            }
        }
        // Only a fresh (<=1s) valid observation after the last press proves
        // unsubmitted; anything else stays on the Unknown path.
        if fresh_intact_at.is_some_and(|t| last_press.is_some_and(|lp| t >= lp)
            && self.backend.now() <= t + Duration::from_secs(1)) {
            return Err(submit_not_taken(presses, eligible, &s.session, message_id, message));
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
  fn CFStringCreateWithBytes(a:*const c_void,bytes:*const u8,len:isize,enc:u32,ext:u8)->*const c_void;
  fn CFRelease(v:*const c_void);
  fn AXUIElementSetAttributeValue(e:*mut c_void,attr:*const c_void,val:*const c_void)->i32;
  fn AXUIElementPerformAction(e:*mut c_void,action:*const c_void)->i32;
  fn AXUIElementCopyAttributeValue(e:*mut c_void,attr:*const c_void,out:*mut *const c_void)->i32;
  fn AXUIElementGetTypeID()->usize;
  fn CFGetTypeID(v:*const c_void)->usize;
  fn CFBooleanGetTypeID()->usize;
  fn CFBooleanGetValue(v:*const c_void)->u8;
  fn CFEqual(a:*const c_void,b:*const c_void)->u8;
  static kCFBooleanTrue:*const c_void;
 }
 pub struct Handle(*mut c_void);
 impl Drop for Handle{fn drop(&mut self){unsafe{bridge_ax_release(self.0)}}}
 struct Cf(*const c_void);
 impl Cf{fn new(s:&str)->Option<Self>{let p=unsafe{CFStringCreateWithBytes(ptr::null(),s.as_ptr(),s.len() as isize,0x08000100,0)};if p.is_null(){None}else{Some(Self(p))}}}
 impl Drop for Cf{fn drop(&mut self){unsafe{CFRelease(self.0)}}}
 impl Cf{
  fn attr(element:*mut c_void,name:&str)->Option<Self>{
   if element.is_null(){return None;}
   let key=Self::new(name)?;let mut value=ptr::null();
   let status=unsafe{AXUIElementCopyAttributeValue(element,key.0,&mut value)};
   if status!=0||value.is_null(){None}else{Some(Self(value))}
  }
 }
 pub struct NativeAx;
 impl AxBackend for NativeAx{
  type Handle=Handle;
  fn scan(&mut self)->Result<Snapshot<Handle>,i32>{let mut st=13;let p=unsafe{bridge_ax_scan(&mut st)};if p.is_null(){return Err(st);}let mut len=0;let bytes=unsafe{bridge_ax_snapshot_json(p,&mut len)};if bytes.is_null()||len>4_194_304{unsafe{bridge_ax_release(p)};return Err(13);}let data=match serde_json::from_slice(unsafe{slice::from_raw_parts(bytes,len)}){Ok(d)=>d,Err(_)=>{unsafe{bridge_ax_release(p)};return Err(13);}};Ok(Snapshot{handle:Handle(p),data})}
  fn same_window(&self,a:&Handle,b:&Handle)->bool{unsafe{bridge_ax_same_window(a.0,b.0)!=0}}
  fn current_window(&self,a:&Handle)->bool{unsafe{bridge_ax_current_window(a.0)!=0}}
  fn set_value(&mut self,a:&Handle,body:&str)->bool{let (Some(k),Some(v))=(Cf::new("AXValue"),Cf::new(body)) else{return false};let e=unsafe{bridge_ax_snapshot_element(a.0,0)};!e.is_null()&&unsafe{AXUIElementSetAttributeValue(e,k.0,v.0)==0}}
  fn press(&mut self,a:&Handle)->bool{let Some(act)=Cf::new("AXPress") else{return false};let b=unsafe{bridge_ax_snapshot_element(a.0,1)};!b.is_null()&&unsafe{AXUIElementPerformAction(b,act.0)==0}}
  fn focus(&mut self,a:&Handle)->bool{let Some(k)=Cf::new("AXFocused") else{return false};let e=unsafe{bridge_ax_snapshot_element(a.0,0)};!e.is_null()&&unsafe{AXUIElementSetAttributeValue(e,k.0,kCFBooleanTrue)==0}}
  fn minimized(&self,a:&Handle)->Option<bool>{
   // Read AXMinimized only from this snapshot's own target window:
   // snapshot window (which=2) must equal both the editor's and the
   // send button's AXWindow. Any mismatch/missing/non-boolean is
   // unknown (None). Never writes AXMinimized, never picks another
   // window, never restores/raises/focuses anything.
   let editor=unsafe{bridge_ax_snapshot_element(a.0,0)};
   let button=unsafe{bridge_ax_snapshot_element(a.0,1)};
   let window=unsafe{bridge_ax_snapshot_element(a.0,2)};
   if editor.is_null()||button.is_null()||window.is_null(){return None;}
   let (Some(ew),Some(bw))=(Cf::attr(editor,"AXWindow"),Cf::attr(button,"AXWindow")) else{return None;};
   let ax_type=unsafe{AXUIElementGetTypeID()};
   if unsafe{CFGetTypeID(ew.0)!=ax_type||CFGetTypeID(bw.0)!=ax_type
       ||CFGetTypeID(window as *const c_void)!=ax_type
       ||CFEqual(ew.0,window as *const c_void)==0
       ||CFEqual(bw.0,window as *const c_void)==0}{return None;}
   let v=Cf::attr(window,"AXMinimized")?;
   if unsafe{CFGetTypeID(v.0)!=CFBooleanGetTypeID()}{return None;}
   Some(unsafe{CFBooleanGetValue(v.0)!=0})
  }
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
        clock: Instant, sets: usize, presses: usize, press_ok: bool, focuses: usize, focus_results: VecDeque<bool>,
        minimized: Option<bool>, minimized_results: Vec<Option<bool>>,
        minimized_calls: std::cell::Cell<usize>,
    }
    impl Fake {
        fn new(scans: Vec<Result<Snapshot<u32>, i32>>) -> Self {
            Self { scans: scans.into_iter().map(|s| (Duration::ZERO,s)).collect(),
                clock: Instant::now(), sets: 0, presses: 0, press_ok: true, focuses: 0, focus_results: VecDeque::new(),
                minimized: Some(false), minimized_results: Vec::new(),
                minimized_calls: std::cell::Cell::new(0) }
        }
    }
    fn row(t: &str) -> Row { Row { role: "user".into(), text: t.into() } }
    fn data(draft: &str, rows: Vec<Row>) -> Snapshot<u32> {
        Snapshot { handle: 1, data: ScanData { session: "s".into(), busy: false,
            editors: 1, sends: 1, rows, draft: Some(draft.into()) } }
    }
    impl AxBackend for Fake {
        type Handle = u32;
        fn scan(&mut self) -> Result<Snapshot<u32>, i32> {
            let (cost, result) = self.scans.pop_front().unwrap_or((Duration::ZERO, Err(12)));
            self.clock += cost; result
        }
        fn same_window(&self,a:&u32,b:&u32)->bool { a == b }
        fn current_window(&self,_:&u32)->bool { true }
        fn set_value(&mut self,_:&u32,_:&str)->bool { self.sets += 1; true }
        fn press(&mut self,_:&u32)->bool { self.presses += 1; self.press_ok }
        fn focus(&mut self,_:&u32)->bool { self.focuses += 1; self.focus_results.pop_front().unwrap_or(true) }
        fn minimized(&self,_:&u32)->Option<bool> {
            let i=self.minimized_calls.get();
            self.minimized_calls.set(i+1);
            self.minimized_results.get(i).copied().unwrap_or(self.minimized)
        }
        fn now(&self)->Instant { self.clock }
        fn wait(&mut self,d:Duration) { self.clock += d; }
    }
    #[test]
    fn g01_recovery_and_timeout() {
        let p = Pause::new();
        let before = vec![row("hi")];
        let after = vec![row("hi"), row("msg")];
        let mut switched = data("unrelated", vec![row("other")]); switched.handle=2;
        let mut busy = data("msg", before.clone()); busy.data.busy=true;
        let mut missing = data("msg", before.clone()); missing.data.sends=0;
        let f = Fake::new(vec![Ok(data("",before.clone())), Err(12), Ok(switched), Ok(busy), Ok(missing),
            Ok(data("msg",before.clone())), Ok(data("",after.clone()))]);
        let mut s = Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));

        for (idx,cost,sets,presses) in [(0,23,0,0),(1,9,1,0),(2,11,1,1)] {
            let expect = if idx==1 {35} else {16}; // D07 zero-press prepress
            let mut f=Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
            f.scans[idx].0=Duration::from_secs(cost);
            let mut s=Sender{backend:f,pause:p.0.clone()};
            assert_eq!(s.send_message("msg",&before),Err(expect));
            assert_eq!((s.backend.sets,s.backend.presses),(sets,presses));
        }
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35)); // D07 zero-press prepress
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
    }
    #[test]
    fn g05_cross_patrol_recovery() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Recovery: proven own draft, zero AXValue, one press, delivered.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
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
            Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
            pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(0,0,0));
    }
    #[test]
    fn g02_draft_history_and_echo_safety() {
        let p=Pause::new(); let before=vec![row("hi")];
        // foreign draft protected
        let mut s=Sender{backend:Fake::new(vec![Ok(data("foreign",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
        // Same-text draft WITHOUT recover_proof: protected, zero press.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(0,0,0));
        for next in [data("edited",before.clone()),data("msg",vec![row("changed")])] {
            let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(next)]),pause:p.0.clone()};
            assert_eq!(s.send_message("msg",&before),Err(16));
            assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        }
        let old=vec![row("msg"),row("hi")]; let shifted=vec![row("hi"),row("msg")];
        assert!(!unique_tail(&old,&old,&shifted,"msg"));
        let extra=vec![row("hi"),row("msg"),row("msg")];
        assert!(!unique_tail(&before,&before,&extra,"msg"));
        let mut f=Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]);
        f.press_ok=false;
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.presses),(1,1));
    }
    #[test]
    fn g03_repress_and_submit_not_taken() {
        let p=Pause::new(); let before=vec![row("hi")];
        // press no-op twice (draft intact), third effective
        let scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))];
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!(s.backend.presses,3);
        // always no-op, draft intact at deadline -> 35, max 3 presses
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,3);
        // draft cleared, no echo -> Unknown path 16, no re-press
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("",before.clone()))));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,1);
    }
    #[test]
    fn g09_minimized_direct_press_unknown_waits() {
        let p=Pause::new(); let before=vec![row("hi")];
        let after=vec![row("hi"),row("msg")];
        // Confirmed minimized: direct AXPress, zero focus even
        // though focus would fail; echo still required.
        let mut f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
        f.minimized=Some(true); f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(1,0,1));
        // Minimized never touches a foreign draft.
        let mut f=Fake::new(vec![Ok(data("foreign",before.clone()))]);
        f.minimized=Some(true);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(34));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(0,0,0));
        // Minimized busy: Err12, zero touch (Busy unchanged).
        let mut busy=data("",before.clone()); busy.data.busy=true;
        let mut f=Fake::new(vec![Ok(busy)]); f.minimized=Some(true);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(12));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(0,0,0));
        // Minimized bounded re-press: max 3, zero focus, Err35.
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut f=Fake::new(scans); f.minimized=Some(true);
        f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(1,0,3));
        // Minimized recovery with proof: zero AXValue, direct press.
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        let mut f=Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
        f.minimized=Some(true); f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:7",Some(&proof)),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(0,0,1));
        // Unknown state, first press: wait. Zero focus/press, Err35
        // (proof retained by caller; retry next patrol).
        let mut f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone()))]);
        f.minimized=None;
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(1,0,0));
        // Unknown on re-press: never re-clicks/focuses, fresh
        // intact observation -> Err35, exactly the first press.
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut f=Fake::new(scans);
        f.minimized=None;
        f.minimized_results=vec![Some(false)];
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!((s.backend.focuses,s.backend.presses),(1,1));
        // Confirmed normal + focus failure stays gated (g04 also
        // covers); minimized flag must not leak into normal path.
        let mut f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("msg",before.clone()))]);
        f.minimized=Some(false); f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!((s.backend.focuses,s.backend.presses),(1,0));
    }
    #[test]
    fn g11_minimized_transient_empty_readback() {
        let p=Pause::new(); let before=vec![row("hi")];
        let after=vec![row("hi"),row("msg")];
        // Minimized AXValue commit lag: placeholder/empty drafts
        // first, exact draft later -> direct press, delivered.
        let mut f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("\n",before.clone())),Ok(data("",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("",after.clone()))]);
        f.minimized=Some(true); f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Ok("full_history"));
        assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(1,0,1));
        // Never commits: Err35 zero-press recoverable, not Unknown.
        let mut f=Fake::new(vec![Ok(data("",before.clone()))]);
        f.minimized=Some(true);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,0);
        // Non-empty different draft still mismatch Unknown.
        let mut f=Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("edited",before.clone()))]);
        f.minimized=Some(true);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,0);
    }
    #[test]
    fn g12_history_changed_proof_and_exact_only() {
        let p=Pause::new(); let before=vec![row("hi")];
        // Write + exact readback, history changed (GPT replying):
        // proof persisted, Err16 history_changed, zero press.
        let proof_path=std::env::temp_dir().join(format!(
            "bridge2-proof-{}-{}",std::process::id(),
            NEXT.fetch_add(1,Ordering::Relaxed)));
        let changed=vec![row("hi"),row("other")];
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("",before.clone())),Ok(data("msg",changed))]),
            pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:9",None,
            Some(&proof_path)),Err(16));
        assert_eq!((s.backend.sets,s.backend.presses),(1,0));
        let raw=fs::read_to_string(&proof_path).unwrap();
        assert!(raw.contains("\"stage\":\"readback\""));
        assert!(raw.contains("\"message_id\":\"gpt:9\""));
        let _=fs::remove_file(&proof_path);
        // Next round: maybe_submitted credential never presses.
        let proof=ProofIn{session:"s".into(),message_id:"gpt:9".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"maybe_submitted".into()};
        let mut s=Sender{backend:Fake::new(vec![
            Ok(data("msg",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner("msg",&before,"gpt:9",Some(&proof)),Err(34));
        assert_eq!((s.backend.sets,s.backend.presses),(0,0));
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
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(0,0,0));
    }
    #[test]
    fn g04_focus_gate_and_fresh_err35() {
        let p=Pause::new(); let before=vec![row("hi")];
        // focus fails before first press: no click, provably unsubmitted -> 35
        let mut f=Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))]);
        f.focus_results=VecDeque::from([false]);
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!((s.backend.presses,s.backend.focuses),(0,1));
        // focus fails on re-press: never re-clicks, fresh intact obs -> 35
        let mut scans=vec![Ok(data("",before.clone()))];
        scans.extend((0..30).map(|_|Ok(data("msg",before.clone()))));
        let mut f=Fake::new(scans);
        f.focus_results=std::iter::once(true).chain(std::iter::repeat(false).take(30)).collect();
        let mut s=Sender{backend:f,pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(35));
        assert_eq!(s.backend.presses,1);
        assert!(s.backend.focuses>=2);
        // stale: intact obs then scan errors until deadline -> Unknown 16, not 35
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..30).map(|_|Err(12)));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        // invalid window obs after intact voids freshness -> 16
        let mut switched=data("msg",before.clone()); switched.handle=2;
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("msg",before.clone()))];
        for _ in 0..30 { let mut x=data("msg",before.clone()); x.handle=2; scans.push(Ok(x)); }
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
    }
    #[test]
    fn g07_clear_own_draft_then_next_sends() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Exhausted own draft: cleared, zero press/focus.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Ok("cleared"));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(1,0,0));
        // Next message then sends normally on the empty draft.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),
            Ok(data("next",before.clone())),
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
    fn g08_clear_busy_or_read_failure_zero_touch() {
        let p=Pause::new(); let before=vec![row("hi")];
        let proof=ProofIn{session:"s".into(),message_id:"gpt:7".into(),pre_submit_users:vec![],
            fingerprint:body_fingerprint("msg"),stage:"readback".into()};
        // Busy: Err12, draft untouched, zero set/focus/press;
        // caller retains intent+proof and retries next patrol.
        let mut busy=data("msg",before.clone()); busy.data.busy=true;
        let mut s=Sender{backend:Fake::new(vec![Ok(busy)]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(12));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(0,0,0));
        // Read failure: scan error propagates, zero touch.
        let mut s=Sender{backend:Fake::new(vec![Err(12)]),
            pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(12));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(0,0,0));
        // Busy on rescan after clear: Err16, still zero press;
        // adapter maps to Retry, next patrol reconciles first.
        let mut busy2=data("",before.clone()); busy2.data.busy=true;
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(busy2)]),pause:p.0.clone()};
        assert_eq!(s.clear_own_draft("msg",&before,"gpt:7",Some(&proof)),Err(16));
        assert_eq!((s.backend.presses,s.backend.focuses),(0,0));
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
            assert_eq!((s.backend.sets,s.backend.focuses,s.backend.presses),(0,0,0));
        }
        // A unique retained suffix remains usable after an old turn slides out.
        let longer=vec![row("older"),row("hi")];
        let mut s=Sender{backend:Fake::new(vec![Ok(data("msg",before.clone())),
            Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),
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
        // clear (same anchor check as re-press), draft retained.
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
        // Readback mismatch after AXValue: no proof (not pre-written).
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("edited",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&proof_path)),Err(16));
        assert!(!proof_path.exists());
        // Own write + exact readback: proof persisted, then delivered.
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone())),Ok(data("",vec![row("hi"),row("msg")]))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&proof_path)),Ok("full_history"));
        let raw=fs::read_to_string(&proof_path).unwrap();
        assert!(raw.contains("\"session\":\"s\""));
        assert!(raw.contains("\"message_id\":\"gpt:7\""));
        assert!(raw.contains(&body_fingerprint("msg")));
        assert!(raw.contains("\"wrote\":true"));
        assert!(raw.contains("\"readback\":true"));
        let _=fs::remove_file(&proof_path);
        // Persist failure (missing dir): zero press, Err35.
        let bad=PathBuf::from(format!("{}.no-dir/proof.json",p.0.display()));
        let mut s=Sender{backend:Fake::new(vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))]),pause:p.0.clone()};
        assert_eq!(s.send_inner_proof("msg",&before,"gpt:7",None,Some(&bad)),Err(35));
        assert_eq!((s.backend.sets,s.backend.presses,s.backend.focuses),(1,0,0));
        // 8137241898: intact obs after presses + busy errors is
        // NOT re-marked fresh: Err16 Unknown; ownership comes
        // only from the persisted proof file (adapter/runtime).
        let mut scans=vec![Ok(data("",before.clone())),Ok(data("msg",before.clone()))];
        scans.extend((0..4).map(|_|Ok(data("msg",before.clone()))));
        scans.extend((0..13).map(|_|Err(12)));
        scans.push(Ok(data("msg",before.clone())));
        scans.extend((0..3).map(|_|Err(12)));
        let mut s=Sender{backend:Fake::new(scans),pause:p.0.clone()};
        assert_eq!(s.send_message("msg",&before),Err(16));
        assert_eq!(s.backend.presses,3);
    }
}
