use crate::channel::{Channel, PublishStream, NET_LIMIT};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use crate::gpt_adapter::{parse_frames, AdapterState, GptAdapter, SendOutcome, Turn};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
/// Per-target read-only session snapshot (D01-D05). A failed read
/// marks it invalid immediately; an empty snapshot is never a
/// new baseline. The stability clock (last_changed_at_ms) is
/// content-based: a failed read does not reset it, so recovery
/// with unchanged turns does not re-serve the 5s send gate.
#[derive(Clone)]
pub struct Snapshot {
    pub turns: Vec<Turn>,
    pub observed_at_ms: u64,
    pub last_changed_at_ms: u64,
    pub valid: bool,
    pub agent_state: AdapterState,
    pub state_observed_at_ms: u64,
    /// Continuous-idle clock for nudge only. Separate from the
    /// content stability clock: a watch sample that is Busy or
    /// Unknown must not re-arm the normal-delivery 5s gate, or
    /// a watch that never reports Idle blocks GPT->Muse forever
    /// on unchanged content (seq2, 2026-12-29).
    pub idle_since_ms: u64,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            turns: vec![],
            observed_at_ms: 0,
            last_changed_at_ms: 0,
            valid: false,
            agent_state: AdapterState::Unknown,
            state_observed_at_ms: 0,
            idle_since_ms: 0,
        }
    }
}
impl Snapshot {
    pub fn fresh(&self, now: u64, heartbeat_ms: u64) -> bool {
        self.valid && now.saturating_sub(self.observed_at_ms) <= heartbeat_ms
    }
    pub fn observe(&mut self, turns: Vec<Turn>, now: u64) {
        // First observation keeps the initial stability baseline;
        // later, only a real content change restarts the clock.
        // !valid alone (a prior read failure) must not: that made
        // intermittent read failures loop the 5s send gate forever
        // on unchanged content.
        if self.observed_at_ms == 0 || turns != self.turns {
            self.last_changed_at_ms = now;
            self.idle_since_ms = now;
        }
        self.turns = turns;
        self.observed_at_ms = now;
        self.valid = true;
    }
    pub fn invalidate(&mut self) {
        self.valid = false;
    }
    /// Watch state observation: Busy/Unknown interrupt idle
    /// timing; entering Idle restarts the continuous-idle clock.
    /// Text changes reset it through observe() as before.
    /// Next patrol cycle started, watch sample pending. The
    /// previous sample stays usable while it is fresh: the
    /// nudge gate already bounds state age to one heartbeat,
    /// content changes reset idle_since via observe(), a
    /// failed history closes valid/fresh, and a failed watch
    /// overwrites the state with Unknown. Zeroing the
    /// timestamp here raced slow cycles (history+watch longer
    /// than the heartbeat): the next cycle erased a just-landed
    /// Idle sample before the woken deliver task reached the
    /// gate, so continuous idle never produced a nudge.
    pub fn mark_state_pending(&mut self) {}
    pub fn observe_state(&mut self, state: AdapterState, now: u64) {
        // Only the nudge idle clock moves here. The content
        // stability clock (last_changed_at_ms) is observe()'s
        // alone, so Busy/Unknown watch samples cannot starve
        // normal delivery; nudge still requires fresh Idle.
        if state != AdapterState::Idle || self.agent_state != AdapterState::Idle {
            self.idle_since_ms = now;
        }
        self.agent_state = state;
        self.state_observed_at_ms = now;
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Agent {
    Gpt,
    Muse,
}
impl Agent {
    pub fn other(self) -> Self {
        match self {
            Agent::Gpt => Agent::Muse,
            Agent::Muse => Agent::Gpt,
        }
    }
    pub fn subject(self) -> &'static str {
        match self {
            Agent::Gpt => "gpt",
            Agent::Muse => "muse",
        }
    }
    fn marker(self) -> &'static str {
        match self {
            Agent::Gpt => "MUSE",
            Agent::Muse => "GPT",
        }
    }
}
// Sources: Bridge 1.0 rust-pm/src/lib.rs, blob
// d775bd54459ae9a93e92b5c863f77c10174ae08a: keys, align,
// capture_multi, gap_frame/context/neighbor/historical_id and seed_gap_ids.
// Only capture identity/continuity is ported; no 1.0 queue or send state.
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn keys(rows: &[Turn]) -> Vec<String> {
    rows.iter().map(|r| digest(&format!("{}\0{}", r.role, r.text))).collect()
}

// Only hashes of observed rows/frames and aliases are retained, not chat
// text. At capacity we keep the existing evidence and fail closed on
// disjoint snapshots; aligned live capture still works. No eviction of
// pending recovery evidence. A checkpoint is independent per source.
const ALIAS_LIMIT: usize = 16_384;
const CHECKPOINT_VERSION: u8 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Tail {
    row: String,
    handled: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Cursor {
    session: Option<String>,
    epoch: u64,
    sequence: u64,
    anchor: Vec<String>,
    tail: Option<Tail>,
    aliases: BTreeSet<String>,
    saturated: bool,
    // If a crash interrupts gap recovery, remaining rows must still use
    // gap evidence; alignment to a partially committed row is not proof.
    gap_in_progress: bool,
    gap_ambiguous: bool,
    gap_emitted: bool,
}
impl Cursor {
    fn empty(session: Option<&str>, epoch: u64) -> Self {
        Self {
            session: session.map(str::to_owned), epoch, sequence: 0,
            anchor: vec![], tail: None, aliases: BTreeSet::new(),
            saturated: false, gap_in_progress: false, gap_ambiguous: false, gap_emitted: false,
        }
    }
    fn remember(&mut self, id: String) {
        if self.aliases.contains(&id) { return; }
        if self.aliases.len() >= ALIAS_LIMIT {
            self.saturated = true;
        } else {
            self.aliases.insert(id);
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    id: String,
    body: String,
    target: String,
    stream: PublishStream,
    at_ms: u64,
    after: Cursor,
    unknown: bool,
    #[serde(default)]
    retried: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Checkpoint {
    version: u8,
    source: String,
    cursor: Cursor,
    pending: Option<Pending>,
}

#[derive(Clone, Debug)]
struct Frame {
    body: String,
    body_key: String,
    primary: String,
    context: String,
}
impl Frame {
    fn seed(&self, cursor: &mut Cursor) {
        for id in [&self.body_key, &self.primary, &self.context] {
            cursor.remember(id.clone());
        }
    }
    fn known_gap(&self, cursor: &Cursor, _ambiguous: bool) -> bool {
        // 0127: no saturated/body-only blanket suppression;
        // only full-context / occurrence evidence suppresses.
        // Only complete-context evidence suppresses.
        cursor.aliases.contains(&self.context)
    }
}

fn frame_rows(agent: Agent, turns: &[Turn], row_keys: &[String]) -> Vec<Vec<Frame>> {
    let mut ordinals: BTreeMap<String, usize> = BTreeMap::new();
    let mut contexts: BTreeMap<String, usize> = BTreeMap::new();
    turns.iter().enumerate().map(|(row, turn)| {
        if turn.role != "assistant" { return vec![]; }
        let prev = row.checked_sub(1).map(|i| row_keys[i].as_str());
        let next = row_keys.get(row + 1).map(String::as_str);
        parse_frames(&turn.text, agent.marker()).into_iter().enumerate().map(|(index, body)| {
            // Direction, frame index, context and occurrence are all
            // fingerprinted. JSON tuples avoid delimiter ambiguity.
            let identity = |kind: &str, a: Option<&str>, b: Option<&str>, ordinal: usize| {
                digest(&serde_json::json!([kind, agent.subject(), agent.other().subject(),
                    &body, index, a, b, ordinal]).to_string())
            };
            let base = identity("gap/v2", prev, None, 0);
            let ordinal = ordinals.entry(base).or_default();
            let primary = identity("gap/v2", prev, None, *ordinal);
            *ordinal += 1;
            let base = identity("gap/v3", prev, next, 0);
            let ordinal = contexts.entry(base).or_default();
            let context = identity("gap/v3", prev, next, *ordinal);
            *ordinal += 1;
            let body_key = digest(&serde_json::json!(["gap/v1", agent.subject(), &body]).to_string());
            Frame { body, body_key, primary, context }
        }).collect()
    }).collect()
}

fn remember_frame(cursor: &mut Cursor, f: &Frame, _historical: bool) {
    f.seed(cursor);
}

fn mark_row(cursor: &mut Cursor, row_keys: &[String], frames: &[Frame], row: usize, handled: usize) {
    cursor.anchor = row_keys[..=row].to_vec();
    cursor.tail = Some(Tail {
        row: row_keys[row].clone(),
        handled: frames[..handled].iter().map(|f| f.body_key.clone()).collect(),
    });
}

fn baseline(agent: Agent, turns: &[Turn], session: Option<&str>, epoch: u64) -> Cursor {
    let mut c = Cursor::empty(session, epoch);
    let k = keys(turns);
    let frames = frame_rows(agent, turns, &k);
    for (row, fs) in frames.iter().enumerate() {
        for f in fs { remember_frame(&mut c, f, true); }
        mark_row(&mut c, &k, fs, row, fs.len());
    }
    c
}

struct Candidate {
    id: String,
    body: String,
    after: Cursor,
}
struct Plan {
    candidate: Option<Candidate>,
    after: Cursor,
    gap: Option<&'static str>,
}

// Plan exactly one publish from an already committed cursor. Non-frame
// rows and historical aliases advance in the same candidate checkpoint.
// No unconfirmed frame is ever skipped by a subsequent candidate.
fn plan(agent: Agent, cursor: &Cursor, turns: &[Turn], unverified_restart: bool) -> Plan {
    let k = keys(turns);
    let frames = frame_rows(agent, turns, &k);
    // A smaller presentation of our already-accounted window is not
    // a new boundary. Keeping the longer anchor prevents A,B,C ->
    // A,B -> A,B,C from publishing C twice.
    if !k.is_empty() && k.len() < cursor.anchor.len() &&
        cursor.anchor.windows(k.len()).any(|w| w == k.as_slice()) {
        return Plan { candidate: None, after: cursor.clone(), gap: Some("history_window_shrunk") };
    }
    let mut c = cursor.clone();
    let mut skip = 0;
    let mut gap = None;
    // Prefix priority only in plan capture, not PubACK align.
    let aligned = if !cursor.anchor.is_empty() && k.len() > cursor.anchor.len()
        && k[..cursor.anchor.len()] == cursor.anchor[..] {
        Ok(cursor.anchor.len())
    } else { align(&cursor.anchor, &k) };
    // A *short* valid overlap can belong to an older identical
    // assistant row (A,user,A -> A,user,A+new). Check 1.0's unique
    // preceding-user boundary before choosing that shorter overlap.
    // Never replace a boundary that already accounts for the tail.
    let tail_recovery = (|| {
        let t = cursor.tail.as_ref()?;
        let prefix_len = cursor.anchor.len().checked_sub(1).filter(|n| *n > 0)?;
        if cursor.anchor.last() != Some(&t.row) || t.handled.is_empty() { return None; }
        let previous = &cursor.anchor[prefix_len - 1];
        if cursor.anchor.iter().filter(|key| *key == previous).count() != 1 ||
            k.iter().filter(|key| *key == previous).count() != 1 { return None; }
        let n = align(&cursor.anchor[..prefix_len], &k).ok()?;
        if n == 0 || n >= frames.len() || k.get(n - 1) != Some(previous) ||
            turns[n].role != "assistant" || k[n] == t.row { return None; }
        if let Ok(boundary) = aligned {
            if boundary > n || turns[n - 1].role != "user" { return None; }
        }
        let observed: Vec<_> = frames[n].iter().map(|f| f.body_key.clone()).collect();
        Some((n, observed.starts_with(&t.handled), t.handled.len()))
    })();
    let mut start = match tail_recovery {
        Some((n, true, handled)) => {
            skip = handled;
            n
        }
        Some((_, false, _)) => {
            gap = Some("mutated_tail");
            0
        }
        None => match aligned {
            Ok(n) => n,
            Err(reason) => {
                gap = Some(reason);
                0
            }
        },
    };
    // Resume the remaining frames in a partially committed row even
    // when the row fingerprint itself has not changed.
    if start > 0 && skip == 0 {
        if let Some(t) = &cursor.tail {
            let row = start - 1;
            if k.get(row) == Some(&t.row) && t.handled.len() < frames[row].len() {
                let observed: Vec<_> = frames[row].iter().map(|f| f.body_key.clone()).collect();
                if observed.starts_with(&t.handled) {
                    start = row;
                    skip = t.handled.len();
                }
            }
        }
    }
    let gap_mode = gap.is_some() || cursor.gap_in_progress;
    c.gap_in_progress = gap_mode;
    c.gap_ambiguous = cursor.gap_ambiguous || gap == Some("ambiguous_history_overlap");
    // Aligned historical rows can seed aliases for newly visible
    // neighbours, but never are considered new publishes.
    for fs in frames.iter().take(start) {
        for f in fs { remember_frame(&mut c, f, true); }
    }
    for row in start..frames.len() {
        let fs = &frames[row];
        let skip_row = if row == start { skip } else { 0 };
        for (idx, f) in fs.iter().enumerate() {
            if idx < skip_row { remember_frame(&mut c, f, false); continue; }
            let suppress = gap_mode &&
                (unverified_restart || f.known_gap(&c, c.gap_ambiguous));
            remember_frame(&mut c, f, suppress);
            mark_row(&mut c, &k, fs, row, idx + 1);
            if suppress { continue; }
            let Some(sequence) = c.sequence.checked_add(1) else {
                return Plan { candidate: None, after: cursor.clone(), gap: Some("sequence_overflow") };
            };
            c.sequence = sequence;
            if gap_mode { c.gap_emitted = true; }
            let id = digest(&serde_json::json!(["capture/v1", agent.subject(), c.epoch,
                &c.session, sequence, &f.primary, &f.context]).to_string());
            return Plan { candidate: Some(Candidate { id, body: f.body.clone(), after: c.clone() }),
                after: c, gap };
        }
        mark_row(&mut c, &k, fs, row, fs.len());
    }
    // A fully observed nonempty snapshot is the new bounded row anchor.
    // On disjoint history, this avoids indefinitely sticking to a
    // vanished old window. Ambiguities are explicitly reported.
    if let Some(row) = frames.len().checked_sub(1) {
        mark_row(&mut c, &k, &frames[row], row, frames[row].len());
    }
    // A gap rebase which only saw historical/ambiguous rows must
    // retain the gap guard until a distinct occurrence is committed.
    // Full snapshot processed: clear gap state, advance cursor.
    c.gap_in_progress = false;
    c.gap_ambiguous = false;
    c.gap_emitted = false;
    Plan { candidate: None, after: c, gap }
}

fn file_path(dir: &Path, agent: Agent) -> PathBuf {
    dir.join(format!("patrol-{}-capture.json", agent.subject()))
}
fn load_checkpoint(path: &Path, agent: Agent) -> io::Result<Option<Checkpoint>> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let dir = std::fs::metadata(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.uid() != dir.uid() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "checkpoint permissions"));
    }
    let cp: Checkpoint = serde_json::from_slice(&std::fs::read(path)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "checkpoint decode"))?;
    if cp.version != CHECKPOINT_VERSION || cp.source != agent.subject() ||
        cp.cursor.aliases.len() > ALIAS_LIMIT || cp.pending.as_ref().is_some_and(|p|
            p.target != agent.other().subject() || p.after.aliases.len() > ALIAS_LIMIT ||
            p.after.session != cp.cursor.session || p.after.epoch != cp.cursor.epoch ||
            cp.cursor.sequence.checked_add(1) != Some(p.after.sequence)) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "checkpoint identity"));
    }
    Ok(Some(cp))
}

fn persist_checkpoint(path: &Path, cp: &Checkpoint) -> io::Result<()> {
    // Same atomic replace / fsync order as Runtime::persist_map.
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), now_ms()));
    let bytes = serde_json::to_vec(cp).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    let result = (|| {
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temp); }
    result
}

fn retry_protected(p: &Pending, current: &PublishStream, now: u64, same_session: bool) -> bool {
    same_session && !p.unknown && p.stream.same_generation(current)
        && p.stream.duplicate_window_ms == current.duplicate_window_ms
        && now.checked_sub(p.at_ms).and_then(|age|
            age.checked_add(NET_LIMIT.as_millis() as u64))
            .is_some_and(|age| age < current.duplicate_window_ms)
}

#[derive(Default)]
pub struct CaptureOutcome {
    pub published: usize,
    pub confirmed: bool,
}

/// Two independent source state machines, each with one pending intent.
pub struct Patrol {
    pub interval: Duration,
    data_dir: PathBuf,
    states: [Option<Checkpoint>; 2],
    loaded: [bool; 2],
    blocked: [bool; 2],
    local_pending: [bool; 2],
    remote_unverified: [bool; 2],
    gap_alert: [bool; 2],
}
impl Patrol {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { interval: Duration::from_secs(5), data_dir, states: [None, None],
            loaded: [false; 2], blocked: [false; 2], local_pending: [false; 2],
            remote_unverified: [false; 2], gap_alert: [false; 2] }
    }
    fn idx(a: Agent) -> usize { match a { Agent::Gpt => 0, Agent::Muse => 1 } }

    fn diagnostic(agent: Agent, kind: &str, reason: &str) {
        crate::telemetry::record(kind, agent.subject(), Some(agent.other().subject()), None, Some(reason));
        eprintln!("patrol capture source={} reason={reason}", agent.subject());
    }
    fn save(&mut self, agent: Agent, cp: Checkpoint) -> bool {
        let idx = Self::idx(agent);
        if persist_checkpoint(&file_path(&self.data_dir, agent), &cp).is_err() {
            // Rename may already have landed. Never overwrite from stale
            // memory after any persistence failure; restart reloads disk.
            self.blocked[idx] = true;
            Self::diagnostic(agent, "capture_unknown", "checkpoint_write");
            return false;
        }
        self.states[idx] = Some(cp);
        true
    }
    fn commit_pending(&mut self, agent: Agent) -> bool {
        let idx = Self::idx(agent);
        let mut cp = self.states[idx].as_ref().expect("loaded").clone();
        let Some(pending) = cp.pending.take() else { return false; };
        cp.cursor = pending.after;
        if !self.save(agent, cp) { return false; }
        self.local_pending[idx] = false;
        crate::telemetry::record("capture_recovered", agent.subject(), Some(agent.other().subject()), None, None);
        true
    }
    async fn publish_intent(
        agent: Agent, p: &Pending, ch: &Channel,
    ) -> Option<crate::channel::PublishReceipt> {
        let ack = ch.publish_with_id(&p.target, &p.body, agent.subject(), &p.id).await.ok()?;
        if ack.stream != p.stream.name || ack.sequence <= p.stream.last_sequence {
            return None;
        }
        let observed = ch.publish_stream().await?;
        if !p.stream.same_generation(&observed) || observed.last_sequence < ack.sequence {
            return None;
        }
        Some(ack)
    }
    fn mark_unknown(&mut self, agent: Agent, reason: &str) {
        let idx = Self::idx(agent);
        let mut cp = self.states[idx].as_ref().expect("loaded").clone();
        if let Some(p) = &mut cp.pending { p.unknown = true; }
        let _ = self.save(agent, cp);
        Self::diagnostic(agent, "capture_unknown", reason);
    }
    pub fn should_ack(outcome: &SendOutcome) -> bool {
        matches!(outcome, SendOutcome::Delivered(_))
    }
    /// Read failure doesn't initialize/advance this source. An accepted
    /// broker duplicate commits the capture cursor but not the counter.
    pub async fn tick_source(
        &mut self, agent: Agent, session: Option<&str>,
        read: Result<Vec<Turn>, String>, ch: &Channel,
        snapshot: &std::sync::Mutex<Snapshot>,
    ) -> CaptureOutcome {
        let mut outcome = CaptureOutcome::default();
        let turns = match read {
            Ok(t) if !t.is_empty() => t,
            _ => {
                snapshot.lock().unwrap().invalidate();
                eprintln!("patrol read failed source={}", agent.subject());
                return outcome;
            }
        };
        snapshot.lock().unwrap().observe(turns.clone(), now_ms());
        let idx = Self::idx(agent);
        let session = session.filter(|s| !s.is_empty());
        if self.blocked[idx] { return outcome; }
        if !self.loaded[idx] {
            self.loaded[idx] = true;
            match load_checkpoint(&file_path(&self.data_dir, agent), agent) {
                Ok(Some(cp)) => {
                    self.remote_unverified[idx] = session.is_none();
                    self.states[idx] = Some(cp);
                }
                Ok(None) => {
                    let cp = Checkpoint { version: CHECKPOINT_VERSION, source: agent.subject().into(),
                        cursor: baseline(agent, &turns, session, now_ms()), pending: None };
                    self.save(agent, cp);
                    return outcome;
                }
                Err(_) => {
                    self.blocked[idx] = true;
                    Self::diagnostic(agent, "capture_unknown", "checkpoint_read");
                    return outcome;
                }
            }
        }

        let cp = self.states[idx].as_ref().expect("loaded").clone();
        if let Some(p) = cp.pending {
            // A parked production intent is not retried on every tick.
            // No AX conversation identifier is invented for GPT.
            if p.unknown {
                if ch.find_publish(&p.stream, &p.target, &p.id, &p.body).await.is_some() {
                    outcome.confirmed = self.commit_pending(agent);
                    return outcome;
                }
                let stream = ch.publish_stream().await;
                let Some(stream) = stream else { return outcome; }; // NATS down: retain
                let same_session = session.map_or(p.after.session.is_none(),
                    |id| p.after.session.as_deref() == Some(id));
                let expired = now_ms().checked_sub(p.at_ms)
                    .is_some_and(|age| age >= stream.duplicate_window_ms);
                if !p.retried && expired && same_session
                    && p.stream.same_generation(&stream) {
                    // Persist retry mark before the one recovery publish.
                    let mut cp2 = self.states[idx].as_ref().unwrap().clone();
                    if let Some(pp) = &mut cp2.pending { pp.retried = true; }
                    if !self.save(agent, cp2) { return outcome; }
                    if let Some(ack) = Self::publish_intent(agent, &p, ch).await {
                        if !ack.duplicate { outcome.published += 1; }
                        outcome.confirmed = self.commit_pending(agent);
                    }
                    return outcome;
                }
                { // archive immediately; recovery below, B/C not blocked
                    // Archive exception credential, then advance cursor.
                    let path = self.data_dir.join(format!(
                        "patrol-{}-exception-{}.json", agent.subject(), p.id));
                    let body = serde_json::json!({"pending": p,
                        "reason": "pending_unknown_unconfirmed"}).to_string();
                    let tmp = path.with_extension("tmp");
                    if std::fs::write(&tmp, body).is_ok()
                        && std::fs::rename(&tmp, &path).is_ok() {
                        Self::diagnostic(agent, "capture_unknown", "pending_archived");
                        self.commit_pending(agent);
                    }
                }
                return outcome;
            }
            let same_session = if let Some(id) = session {
                p.after.session.as_deref() == Some(id)
            } else {
                self.local_pending[idx] && p.after.session.is_none() &&
                    align(&p.after.anchor, &keys(&turns)).is_ok()
            };
            let stream = ch.publish_stream().await;
            if stream.as_ref().is_some_and(|s| retry_protected(&p, s, now_ms(), same_session)) {
                match Self::publish_intent(agent, &p, ch).await {
                    Some(ack) => {
                        if ack.duplicate { crate::telemetry::record("deduped", agent.subject(), Some(agent.other().subject()), Some(&p.id), None); } else { outcome.published += 1; }
                        outcome.confirmed = self.commit_pending(agent);
                    }
                    _ => Self::diagnostic(agent, "capture_unknown", "pending_puback_unknown"),
                }
            } else if ch.find_publish(&p.stream, &p.target, &p.id, &p.body).await.is_some() {
                outcome.confirmed = self.commit_pending(agent);
            } else {
                self.mark_unknown(agent, "pending_identity_or_window_unknown");
            }
            // Recovery is an independent bounded cycle; never overtake
            // its intent or consume the normal delivery/nudge permit.
            return outcome;
        }
        if cp.cursor.session.as_deref() != session {
            Self::diagnostic(agent, "capture_gap", "source_session_changed");
            self.gap_alert[idx] = true;
            let next = Checkpoint { cursor: baseline(agent, &turns, session, now_ms()), ..cp };
            self.save(agent, next);
            self.remote_unverified[idx] = false;
            return outcome;
        }

        let mut reported_gap = false;
        loop {
            let cp = self.states[idx].as_ref().expect("loaded").clone();
            let plan = plan(agent, &cp.cursor, &turns, self.remote_unverified[idx]);
            if let Some(reason) = plan.gap {
                if !reported_gap && !self.gap_alert[idx] {
                    Self::diagnostic(agent, "capture_gap", reason);
                    self.gap_alert[idx] = true;
                }
                reported_gap = true;
            }
            let Some(candidate) = plan.candidate else {
                let gap_pending = plan.after.gap_in_progress;
                if cp.cursor != plan.after && !self.save(agent, Checkpoint { cursor: plan.after, ..cp }) {
                    return outcome;
                }
                self.remote_unverified[idx] = false;
        // Archived exception recovery: one bounded attempt per tick.
        if let Ok(entries) = std::fs::read_dir(&self.data_dir) {
            let prefix = format!("patrol-{}-exception-", agent.subject());
            let mut files: Vec<_> = entries.flatten().filter(|e| { let n=e.file_name().to_string_lossy().to_string(); n.starts_with(&prefix) && n.ends_with(".json") }).collect();
            files.sort_by_key(|e| e.file_name());
            if !files.is_empty() {
                let start = ((now_ms() / 5000) as usize) % files.len();
                files.rotate_left(start);
                files.truncate(3); // bounded budget, rotating start
            }
            for e in files {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.starts_with(&prefix) || !name.ends_with(".json") { continue; }
                let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
                let Ok(p) = serde_json::from_value::<Pending>(v["pending"].clone()) else { continue };
                if ch.find_publish(&p.stream, &p.target, &p.id, &p.body).await.is_some() {
                    let _ = std::fs::remove_file(e.path()); continue;
                }
                let same_session = session.map_or(p.after.session.is_none(),
                    |id| p.after.session.as_deref() == Some(id));
                if let Some(stream) = ch.publish_stream().await {
                    let expired = now_ms().checked_sub(p.at_ms)
                        .is_some_and(|age| age >= stream.duplicate_window_ms);
                    if expired && same_session && p.stream.same_generation(&stream) {
                        if let Some(ack) = Self::publish_intent(agent, &p, ch).await {
                            if !ack.duplicate { outcome.published += 1; }
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                } // each archived gets a chance; A failure skips to B/C
            }
        }
                if !reported_gap && !gap_pending && self.gap_alert[idx] {
                    crate::telemetry::record("capture_aligned", agent.subject(), Some(agent.other().subject()), None, None);
                    self.gap_alert[idx] = false;
                }
                return outcome;
            };
            let Some(identity) = ch.publish_stream().await else {
                Self::diagnostic(agent, "capture_unknown", "stream_metadata");
                return outcome;
            };
            crate::telemetry::record("discovered", agent.subject(), Some(agent.other().subject()), Some(&candidate.id), None);
            let p = Pending {
                id: candidate.id, body: candidate.body, target: agent.other().subject().into(),
                stream: identity, at_ms: now_ms(), after: candidate.after, unknown: false, retried: false,
            };
            if !self.save(agent, Checkpoint { pending: Some(p.clone()), ..cp }) { return outcome; }
            self.local_pending[idx] = true;
            match Self::publish_intent(agent, &p, ch).await {
                Some(ack) => {
                    if ack.duplicate { crate::telemetry::record("deduped", agent.subject(), Some(agent.other().subject()), Some(&p.id), None); } else { outcome.published += 1; }
                    if !self.commit_pending(agent) { return outcome; }
                    outcome.confirmed = true;
                }
                _ => {
                    Self::diagnostic(agent, "capture_unknown", "puback_unknown");
                    return outcome;
                }
            }
        }
    }
    pub async fn tick(
        &mut self,
        _hb: &Heartbeat,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
        ch: &Channel,
    ) -> usize {
        let snap = std::sync::Mutex::new(Snapshot::default());
        let mut published = 0;
        published += self
            .tick_source(
                Agent::Gpt,
                None,
                gpt.read_session().map_err(|e| e.to_string()),
                ch,
                &snap,
            )
            .await.published;
        published += self
            .tick_source(Agent::Muse, Some(&muse.session_id), muse.history(), ch, &snap)
            .await.published;
        published
    }
    pub async fn run(
        &mut self,
        hb: &Heartbeat,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
        ch: &Channel,
        ticks: usize,
    ) -> usize {
        let mut rx = hb.subscribe().expect("heartbeat");
        let mut total = 0;
        for _ in 0..ticks {
            loop {
                match rx.recv().await {
                    Ok(_) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return total,
                }
            }
            total += self.tick(hb, gpt, muse, ch).await;
            let _ = self.channel_ok(ch).await;
        }
        total
    }
    pub async fn channel_ok(&self, ch: &Channel) -> bool {
        ch.consumer_info("gpt").await.is_some() && ch.consumer_info("muse").await.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn turn(text: &str) -> Turn {
        Turn {
            role: "assistant".into(),
            text: text.into(),
        }
    }
    #[test]
    fn t0127_saturated_same_body() {
        let old = turn("BRIDGE-BEGIN-MUSE\nsame\nBRIDGE-END-MUSE");
        let hist = vec![old.clone()];
        let mut c = baseline(Agent::Gpt, &hist, None, 1);
        c.saturated = true;
        // Same snapshot: no repeat. Same body new occurrence: sends.
        assert!(plan(Agent::Gpt, &c, &hist, false).candidate.is_none());
        let user = Turn { role: "user".into(), text: "u".into() };
        let cur = vec![old.clone(), user, old.clone()];
        let first = plan(Agent::Gpt, &c, &cur, false).candidate.unwrap();
        assert_eq!(first.body, "same");
        assert!(plan(Agent::Gpt, &first.after, &cur, false).candidate.is_none());
        // True no-overlap history_gap + saturated still finds new.
        let disjoint = vec![turn("other"), turn("BRIDGE-BEGIN-MUSE\nnew\nBRIDGE-END-MUSE")];
        let p = plan(Agent::Gpt, &c, &disjoint, false);
        assert_eq!(p.gap, Some("history_gap"));
        assert_eq!(p.candidate.unwrap().body, "new");
    }
    #[test]
    fn rolling_duplicate() {
        // D01: aligned identical body is a distinct occurrence;
        // a user echo is never a source frame.
        let old = turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE");
        let hist = vec![old.clone()];
        let c = baseline(Agent::Gpt, &hist, None, 1);
        assert!(plan(Agent::Gpt, &c, &hist, false).candidate.is_none());
        let user = Turn { role: "user".into(), text: old.text.clone() };
        let cur = vec![old.clone(), user, old.clone()];
        let first = plan(Agent::Gpt, &c, &cur, false).candidate.unwrap();
        assert_eq!(first.body, "old");
        assert!(plan(Agent::Gpt, &first.after, &cur, false).candidate.is_none());
        // Multiple frames in one row and a growing assistant tail.
        let second_row = turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE\nBRIDGE-BEGIN-MUSE\nnew\nBRIDGE-END-MUSE");
        let expanded = vec![cur[0].clone(), cur[1].clone(), second_row];
        let second = plan(Agent::Gpt, &first.after, &expanded, false).candidate.unwrap();
        assert_eq!(second.body, "new");
        assert_ne!(first.id, second.id);
        assert!(plan(Agent::Gpt, &second.after, &expanded, false).candidate.is_none());
        let mut multi = expanded.clone();
        multi.push(turn("BRIDGE-BEGIN-MUSE\nsame\nBRIDGE-END-MUSE\nBRIDGE-BEGIN-MUSE\nsame\nBRIDGE-END-MUSE"));
        let a = plan(Agent::Gpt, &second.after, &multi, false).candidate.unwrap();
        let b = plan(Agent::Gpt, &a.after, &multi, false).candidate.unwrap();
        assert_eq!(a.body, b.body); assert_ne!(a.id, b.id);
        assert!(plan(Agent::Gpt, &b.after, &multi, false).candidate.is_none());
        // A streaming incomplete END never publishes.
        let mut incomplete = expanded.clone();
        incomplete.push(turn("BRIDGE-BEGIN-MUSE\npartial"));
        let p = plan(Agent::Gpt, &second.after, &incomplete, false);
        assert!(p.candidate.is_none());
        let mut complete = expanded;
        complete.push(turn("BRIDGE-BEGIN-MUSE\npartial\nBRIDGE-END-MUSE"));
        // 0127: ambiguity may republish once; drain to partial.
        let mut cur = p.after.clone(); let mut bodies = vec![];
        for _ in 0..10 { match plan(Agent::Gpt, &cur, &complete, false).candidate {
            Some(cand) => { bodies.push(cand.body.clone()); cur = cand.after; }
            None => break } }
        assert_eq!(bodies.last().map(String::as_str), Some("partial"));
        assert!(plan(Agent::Gpt, &cur, &complete, false).candidate.is_none());
    }
    #[test]
    fn a06_gap_ambiguous_publishes_nothing() {
        // D02: shrink old window, don't replay history; then
        // rebase so forward progress resumes. Disjoint visible
        // new context is recoverable, not permanently silenced.
        let hist: Vec<_> = ["A", "B", "C"].iter()
            .map(|x| turn(&format!("BRIDGE-BEGIN-MUSE\n{x}\nBRIDGE-END-MUSE"))).collect();
        let c = baseline(Agent::Gpt, &hist, None, 1);
        let shrunk = &hist[..2];
        let p = plan(Agent::Gpt, &c, shrunk, false);
        assert!(p.candidate.is_none());
        assert!(p.gap.is_some());
        assert!(plan(Agent::Gpt, &p.after, &hist, false).candidate.is_none());
        let mut next = shrunk.to_vec();
        next.push(turn("new ordinary context"));
        next.push(turn("BRIDGE-BEGIN-MUSE\nD\nBRIDGE-END-MUSE"));
        let mut cur = p.after.clone(); let mut bodies = vec![];
        for _ in 0..10 { match plan(Agent::Gpt, &cur, &next, false).candidate {
            Some(cand) => { bodies.push(cand.body.clone()); cur = cand.after; }
            None => break } }
        assert_eq!(bodies.last().map(String::as_str), Some("D"));
        assert!(plan(Agent::Gpt, &cur, &next, false).candidate.is_none());
        let disjoint = vec![turn("different context"), turn("BRIDGE-BEGIN-MUSE\nD\nBRIDGE-END-MUSE")];
        assert_eq!(plan(Agent::Gpt, &c, &disjoint, false).candidate.unwrap().body, "D");
        // Across a GPT restart without identity, the same disjoint
        // snapshot must be explicitly ambiguous, not replayed.
        assert!(plan(Agent::Gpt, &c, &disjoint, true).candidate.is_none());
    }
    #[test]
    fn read_failure_unchanged_keeps_stability() {
        // First observation starts the stability clock.
        let mut s = Snapshot::default();
        s.observe(vec![turn("hi")], 1_000);
        assert_eq!(s.last_changed_at_ms, 1_000);
        // Read failure invalidates (no send on stale snapshot)...
        s.invalidate();
        assert!(!s.valid);
        assert!(!s.fresh(20_000, 5_000));
        // ...but recovery with identical content does not reset
        // the clock: fresh valid snapshot may send at once.
        s.observe(vec![turn("hi")], 20_000);
        assert!(s.valid);
        assert!(s.fresh(20_000, 5_000));
        assert_eq!(s.last_changed_at_ms, 1_000);
        assert!(20_000u64.saturating_sub(s.last_changed_at_ms) >= 5_000);
        // Repeated fail/recover cycles on unchanged content
        // never re-arm the gate.
        for now in [30_000, 40_000, 50_000] {
            s.invalidate();
            s.observe(vec![turn("hi")], now);
            assert_eq!(s.last_changed_at_ms, 1_000);
        }
        // Content that changed during the failure gap resets it.
        s.invalidate();
        s.observe(vec![turn("new")], 60_000);
        assert_eq!(s.last_changed_at_ms, 60_000);
        assert!(60_000u64.saturating_sub(s.last_changed_at_ms) < 5_000);
    }
    #[test]
    fn idle_timing_state_transitions() {
        let mut s = Snapshot::default();
        s.observe(vec![turn("hi")], 0);
        s.observe_state(AdapterState::Busy, 10_000);
        assert_eq!(s.idle_since_ms, 10_000);
        s.observe_state(AdapterState::Busy, 70_000);
        assert_eq!(s.idle_since_ms, 70_000);
        s.observe_state(AdapterState::Idle, 80_000);
        assert_eq!(s.idle_since_ms, 80_000);
        s.observe_state(AdapterState::Idle, 90_000);
        assert_eq!(s.idle_since_ms, 80_000);
        s.observe_state(AdapterState::Unknown, 100_000);
        assert_eq!(s.idle_since_ms, 100_000);
        s.observe_state(AdapterState::Idle, 110_000);
        assert_eq!(s.idle_since_ms, 110_000);
        // State samples never re-arm the delivery stability
        // clock: content was last changed at t=0.
        assert_eq!(s.last_changed_at_ms, 0);
        s.observe(vec![turn("new")], 120_000);
        assert_eq!(s.last_changed_at_ms, 120_000);
        s.mark_state_pending();
        // Pending next cycle must not erase the landed sample;
        // freshness at the nudge gate bounds its usable age.
        assert_eq!(s.state_observed_at_ms, 110_000);
        assert_eq!(s.last_changed_at_ms, 120_000);
    }
    #[test]
    fn source_baseline_independent() {
        // D02: baselines and directions are independent.
        let hist = vec![turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE")];
        let g = baseline(Agent::Gpt, &hist, None, 1);
        let m = baseline(Agent::Muse, &hist, Some("thread"), 1);
        let mut cur = hist.clone();
        cur.push(turn("BRIDGE-BEGIN-MUSE\nnew\nBRIDGE-END-MUSE"));
        assert_eq!(plan(Agent::Gpt, &g, &cur, false).candidate.unwrap().body, "new");
        assert!(plan(Agent::Muse, &m, &cur, false).candidate.is_none());
        let mut s = Snapshot::default();
        assert!(!s.fresh(1000, 5000));
        s.observe(hist, 1000);
        assert!(s.fresh(6000, 5000));
        assert!(!s.fresh(6001, 5000));
        assert_eq!(s.last_changed_at_ms, 1000);
        s.invalidate();
        assert!(!s.fresh(1000, 5000));
    }
    fn test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bridge2-a06-{label}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    fn make_pending(cursor: &Cursor, candidate: Candidate, stream: PublishStream, at_ms: u64) -> Checkpoint {
        Checkpoint { version: CHECKPOINT_VERSION, source: "muse".into(), cursor: cursor.clone(),
            pending: Some(Pending { id: candidate.id, body: candidate.body, target: "gpt".into(),
                stream, at_ms, after: candidate.after, unknown: false, retried: false }) }
    }

    #[test]
    fn a06_checkpoint_recovery_guards() {
        // D04: exact durable intent and cursor round trip; don't
        // advance until acknowledgment; expired/mismatched/unknown
        // session cannot be retried. A write fault blocks only one source.
        let dir = test_dir("state");
        let hist = vec![turn("origin")];
        let c = baseline(Agent::Muse, &hist, Some("thread"), 1);
        let mut cur = hist.clone();
        cur.push(turn("BRIDGE-BEGIN-GPT\nmsg\nBRIDGE-END-GPT"));
        let candidate = plan(Agent::Muse, &c, &cur, false).candidate.unwrap();
        let stream = PublishStream { name:"test".into(), created:"1".into(),
            duplicate_window_ms:120_000, last_sequence:0 };
        let cp = make_pending(&c, candidate, stream.clone(), 1000);
        let file = file_path(&dir, Agent::Muse);
        persist_checkpoint(&file, &cp).unwrap();
        let loaded = load_checkpoint(&file, Agent::Muse).unwrap().unwrap();
        assert_eq!(loaded.cursor, c);
        let pending = loaded.pending.as_ref().unwrap();
        assert_eq!(pending.id, cp.pending.as_ref().unwrap().id);
        assert!(retry_protected(pending, &stream, 2000, true));
        assert!(!retry_protected(pending, &stream, 121_000, true));
        assert!(!retry_protected(pending, &stream, 2000, false));
        let mut other = stream.clone(); other.created = "2".into();
        assert!(!retry_protected(pending, &other, 2000, true));
        assert!(!retry_protected(pending, &stream, 999, true));
        assert!(load_checkpoint(&file_path(&dir, Agent::Gpt), Agent::Gpt).unwrap().is_none());
        let mut patrol = Patrol::new(dir.clone());
        patrol.states[1] = Some(loaded);
        assert!(patrol.commit_pending(Agent::Muse));
        let committed = load_checkpoint(&file, Agent::Muse).unwrap().unwrap();
        assert!(committed.pending.is_none());
        assert!(plan(Agent::Muse, &committed.cursor, &cur, false).candidate.is_none());
        // A directory at the target path forces rename failure.
        std::fs::create_dir(file_path(&dir, Agent::Gpt)).unwrap();
        let other_cp = Checkpoint { source:"gpt".into(),
            cursor: baseline(Agent::Gpt, &hist, None, 1), version: CHECKPOINT_VERSION, pending:None };
        assert!(!patrol.save(Agent::Gpt, other_cp));
        assert!(patrol.blocked[0]); assert!(!patrol.blocked[1]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    #[ignore]
    async fn a06_duplicate_id_dedup() {
        // D03: fresh isolated NATS (NOT production), persist intent,
        // publish once without committing (simulated lost PubAck),
        // then reconstruct Patrol from disk. Consumer sees one sequence.
        let ch = Channel::connect_stream("nats://127.0.0.1:14227", "AGENT_A06", std::env::var("BRIDGE_TEST_NATS_TOKEN").ok().as_deref()).await.unwrap();
        let dir = test_dir("nats");
        let hist = vec![turn("origin")];
        let c = baseline(Agent::Muse, &hist, Some("thread"), now_ms());
        let mut cur = hist;
        cur.push(turn("BRIDGE-BEGIN-GPT\nmsg\nBRIDGE-END-GPT"));
        let stream = ch.publish_stream().await.unwrap();
        assert_eq!(stream.last_sequence, 0, "fresh isolated store required");
        let candidate = plan(Agent::Muse, &c, &cur, false).candidate.unwrap();
        let cp = make_pending(&c, candidate, stream, now_ms());
        persist_checkpoint(&file_path(&dir, Agent::Muse), &cp).unwrap();
        let p = cp.pending.as_ref().unwrap();
        let ack = ch.publish_with_id("gpt", &p.body, "muse", &p.id).await.unwrap();
        assert!(!ack.duplicate);
        // Pinpoint raw readback independently of the restart path.
        assert_eq!(ch.find_publish(&p.stream, "gpt", &p.id, &p.body).await, Some(ack.sequence));
        assert_eq!(ch.find_publish(&p.stream, "gpt", &p.id, "wrong-body").await, None);
        assert_eq!(ch.find_publish(&p.stream, "gpt", "wrong-id", &p.body).await, None);
        // Same ID returns duplicate with original sequence, explicitly
        // exercising the actual locked async-nats return field.
        let again = ch.publish_with_id("gpt", &p.body, "muse", &p.id).await.unwrap();
        assert!(again.duplicate); assert_eq!(ack.sequence, again.sequence);
        let mut restarted = Patrol::new(dir.clone());
        let snap = std::sync::Mutex::new(Snapshot::default());
        let out = restarted.tick_source(Agent::Muse, Some("thread"), Ok(cur.clone()), &ch, &snap).await;
        assert!(out.confirmed); assert_eq!(out.published, 0);
        let saved = load_checkpoint(&file_path(&dir, Agent::Muse), Agent::Muse).unwrap().unwrap();
        assert!(saved.pending.is_none());
        // Reconstruct a lost local commit outside the duplicate window:
        // positive readback settles the same ID with no new publish.
        let mut expired = cp.clone();
        expired.pending.as_mut().unwrap().at_ms = 0;
        persist_checkpoint(&file_path(&dir, Agent::Muse), &expired).unwrap();
        let mut restarted = Patrol::new(dir.clone());
        let out = restarted.tick_source(Agent::Muse, Some("thread"), Ok(cur), &ch, &snap).await;
        assert!(out.confirmed); assert_eq!(out.published, 0);
        assert_eq!(ch.publish_stream().await.unwrap().last_sequence, ack.sequence);
        let consumer = ch.consumer("gpt").await.unwrap();
        let (body, msg) = crate::channel::next_body(&consumer).await.unwrap().unwrap();
        assert_eq!(body, "msg");
        msg.ack().await.unwrap();
        assert!(crate::channel::next_body(&consumer).await.unwrap().is_none());
        let saved = load_checkpoint(&file_path(&dir, Agent::Muse), Agent::Muse).unwrap().unwrap();
        let mut new_rows = vec![turn("origin"), turn("BRIDGE-BEGIN-GPT\nmsg\nBRIDGE-END-GPT")];
        new_rows.push(turn("BRIDGE-BEGIN-GPT\nnever-republish\nBRIDGE-END-GPT"));
        let next = plan(Agent::Muse, &saved.cursor, &new_rows, false).candidate.unwrap();
        let mut wrong = ch.publish_stream().await.unwrap();
        wrong.created = "replaced-stream".into();
        let pending = make_pending(&saved.cursor, next, wrong, now_ms());
        persist_checkpoint(&file_path(&dir, Agent::Muse), &pending).unwrap();
        let mut restarted = Patrol::new(dir.clone());
        let out = restarted.tick_source(Agent::Muse, Some("thread"), Ok(new_rows), &ch, &snap).await;
        assert!(!out.confirmed); assert_eq!(out.published, 0);
        assert!(load_checkpoint(&file_path(&dir, Agent::Muse), Agent::Muse).unwrap().unwrap().pending.unwrap().unknown);
        assert_eq!(ch.publish_stream().await.unwrap().last_sequence, ack.sequence);
        std::fs::remove_dir_all(dir).unwrap();
    }

}

fn align(old: &[String], current: &[String]) -> Result<usize, &'static str> {
    if old.is_empty() { return Ok(0); }
    if old == current { return Ok(current.len()); }
    let mut hits = (1..=old.len().min(current.len()))
        .filter(|&n| old[old.len()-n..] == current[..n]);
    let overlap = hits.next();
    if hits.next().is_some() { return Err("ambiguous_history_overlap"); }
    if overlap == Some(old.len()) { return Ok(old.len()); }
    if current.len() > old.len() {
        let mut expanded = current.windows(old.len()).enumerate().filter(|(_, w)| *w == old);
        if let Some((i, _)) = expanded.next() {
            if overlap.is_some() || expanded.next().is_some() {
                return Err("ambiguous_history_overlap");
            }
            return Ok(i + old.len());
        }
    }
    overlap.ok_or("history_gap")
}
