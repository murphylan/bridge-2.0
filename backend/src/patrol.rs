use crate::channel::Channel;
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
/// new baseline.
#[derive(Clone)]
pub struct Snapshot {
    pub turns: Vec<Turn>,
    pub observed_at_ms: u64,
    pub last_changed_at_ms: u64,
    pub valid: bool,
    pub agent_state: AdapterState,
    pub state_observed_at_ms: u64,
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
        }
    }
}
impl Snapshot {
    pub fn fresh(&self, now: u64, heartbeat_ms: u64) -> bool {
        self.valid && now.saturating_sub(self.observed_at_ms) <= heartbeat_ms
    }
    pub fn observe(&mut self, turns: Vec<Turn>, now: u64) {
        if !self.valid || turns != self.turns {
            self.last_changed_at_ms = now;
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
    /// History updated, watch sample pending: previous state is
    /// no longer usable for nudge until the new sample lands,
    /// without resetting the continuous-idle clock.
    pub fn mark_state_pending(&mut self) {
        self.state_observed_at_ms = 0;
    }
    pub fn observe_state(&mut self, state: AdapterState, now: u64) {
        if state != AdapterState::Idle || self.agent_state != AdapterState::Idle {
            self.last_changed_at_ms = now;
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
/// Baseline belongs to the source direction: each source
/// initializes, collects and advances independently (D02).
pub struct Patrol {
    pub interval: Duration,
    pub data_dir: std::path::PathBuf,
    seen: [Vec<String>; 2],
    initialized: [bool; 2],
}
impl Patrol {
    pub fn new() -> Self {
        Self {
            interval: Duration::from_secs(5),
            data_dir: std::path::PathBuf::from(
                std::env::var("BRIDGE_DATA_DIR").unwrap_or_else(|_| {
                    format!("{}/.bridge-2.0", std::env::var("HOME").unwrap_or_default())
                }),
            ),
            seen: [vec![], vec![]],
            initialized: [false, false],
        }
    }
    fn idx(a: Agent) -> usize {
        match a {
            Agent::Gpt => 0,
            Agent::Muse => 1,
        }
    }
    fn frames(from: Agent, turns: &[Turn]) -> Vec<String> {
        turns
            .iter()
            .flat_map(|t| parse_frames(&t.text, from.marker()))
            .collect()
    }
    pub fn init_baseline(&mut self, gpt: &[Turn], muse: &[Turn]) {
        self.seen[0] = Self::frames(Agent::Gpt, gpt);
        self.seen[1] = Self::frames(Agent::Muse, muse);
        self.initialized = [true, true];
    }
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized[Self::idx(from)] {
            return vec![];
        }
        let cur = Self::frames(from, turns);
        let prev = &self.seen[Self::idx(from)];
        // 1.0 align (rust-pm lib.rs:1429) adapted: unique overlap only
        match align(prev, &cur) {
            Ok(n) => cur[n..].to_vec(),
            Err(_) => vec![],
        }
    }
    pub fn advance(&mut self, from: Agent, body: &str) {
        self.seen[Self::idx(from)].push(body.to_string());
    }
    pub fn should_ack(outcome: &SendOutcome) -> bool {
        matches!(outcome, SendOutcome::Delivered(_))
    }
    /// One source direction. Read failure neither initializes nor
    /// advances this source and never blocks the other source.
    pub async fn tick_source(
        &mut self,
        agent: Agent,
        read: Result<Vec<Turn>, String>,
        ch: &Channel,
        snapshot: &std::sync::Mutex<Snapshot>,
    ) -> usize {
        let turns = match read {
            Ok(t) => t,
            Err(e) => {
                snapshot.lock().unwrap().invalidate();
                eprintln!("patrol read failed source={} reason={e}", agent.subject());
                return 0;
            }
        };
        snapshot.lock().unwrap().observe(turns.clone(), now_ms());
        let idx = Self::idx(agent);
        if !self.initialized[idx] {
            // F02 restart recovery: pending checkpoint means a publish
            // intent was persisted but not confirmed; keep it for
            // same-ID recovery, do not blind-replay history.
            let ckpt = self.data_dir
                .join(format!("patrol-{}-pending.json", agent.subject()));
            if let Ok(raw) = std::fs::read_to_string(&ckpt) {
                eprintln!("patrol pending recovery source={} bytes={}", agent.subject(), raw.len());
            }
            self.seen[idx] = Self::frames(agent, &turns);
            self.initialized[idx] = true;
            return 0;
        }
        let mut published = 0;
        for body in self.new_frames(agent, &turns) {
            // A06 stable occurrence ID: source + preceding context +
            // occurrence count, never body hash alone or random.
            let seen = &self.seen[idx];
            let occ = seen.iter().filter(|b| *b == &body).count();
            let ctx = seen.last().cloned().unwrap_or_default();
            let mut h: u64 = 0xcbf29ce484222325;
            for b in format!("{}|{}|{}|{}", agent.subject(), ctx, body, occ).bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            let msg_id = format!("{}-{:016x}", agent.subject(), h);
            // F02: atomic pending-intent checkpoint in data_dir
            let ckpt = self.data_dir
                .join(format!("patrol-{}-pending.json", agent.subject()));
            let tmp = ckpt.with_extension("tmp");
            if std::fs::write(&tmp, format!("{{\"msgId\":\"{}\",\"body\":{:?}}}", msg_id, body)).is_err()
                || std::fs::rename(&tmp, &ckpt).is_err() {
                eprintln!("patrol checkpoint failed source={}", agent.subject());
                break;
            }
            let frame = body.clone();
            match ch.publish_with_id(agent.other().subject(), &frame, agent.subject(), &msg_id).await {
                Ok(duplicate) => {
                    if !duplicate { published += 1; }
                self.advance(agent, &body);
                    let _ = std::fs::remove_file(&ckpt);
                }
                Err(_) => {
                crate::telemetry::record("publish_fail", agent.subject(), Some(agent.other().subject()), None, Some("publish_failed"));
                eprintln!("patrol publish failed source={}", agent.subject());
                break;
                }
            }
        }
        published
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
                gpt.read_session().map_err(|e| e.to_string()),
                ch,
                &snap,
            )
            .await;
        published += self
            .tick_source(Agent::Muse, muse.history(), ch, &snap)
            .await;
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
    fn rolling_duplicate() {
        let mut p = Patrol::new();
        let hist = vec![turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE")];
        p.init_baseline(&hist, &[]);
        assert!(p.new_frames(Agent::Gpt, &hist).is_empty());
        let cur = vec![
            turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE"),
            turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE"),
        ];
        assert_eq!(p.new_frames(Agent::Gpt, &cur), vec!["old".to_string()]);
        p.advance(Agent::Gpt, "old");
        assert!(p.new_frames(Agent::Gpt, &cur).is_empty());
    }
    #[test]
    fn a06_gap_ambiguous_publishes_nothing() {
        // D01/D02 counterexample: seen [A,B,C], shrunk window [A,B]
        let mut p = Patrol::new();
        let hist = vec![
            turn("BRIDGE-BEGIN-MUSE\nA\nBRIDGE-END-MUSE"),
            turn("BRIDGE-BEGIN-MUSE\nB\nBRIDGE-END-MUSE"),
            turn("BRIDGE-BEGIN-MUSE\nC\nBRIDGE-END-MUSE"),
        ];
        p.init_baseline(&hist, &[]);
        let shrunk = vec![
            turn("BRIDGE-BEGIN-MUSE\nA\nBRIDGE-END-MUSE"),
            turn("BRIDGE-BEGIN-MUSE\nB\nBRIDGE-END-MUSE"),
        ];
        assert!(p.new_frames(Agent::Gpt, &shrunk).is_empty());
    }
    #[test]
    fn idle_timing_state_transitions() {
        let mut s = Snapshot::default();
        s.observe(vec![turn("hi")], 0);
        s.observe_state(AdapterState::Busy, 10_000);
        assert_eq!(s.last_changed_at_ms, 10_000);
        s.observe_state(AdapterState::Busy, 70_000);
        assert_eq!(s.last_changed_at_ms, 70_000);
        s.observe_state(AdapterState::Idle, 80_000);
        assert_eq!(s.last_changed_at_ms, 80_000);
        s.observe_state(AdapterState::Idle, 90_000);
        assert_eq!(s.last_changed_at_ms, 80_000);
        s.observe_state(AdapterState::Unknown, 100_000);
        assert_eq!(s.last_changed_at_ms, 100_000);
        s.observe_state(AdapterState::Idle, 110_000);
        assert_eq!(s.last_changed_at_ms, 110_000);
        s.observe(vec![turn("new")], 120_000);
        assert_eq!(s.last_changed_at_ms, 120_000);
        s.mark_state_pending();
        assert_eq!(s.state_observed_at_ms, 0);
        assert_eq!(s.last_changed_at_ms, 120_000);
    }
    #[test]
    fn source_baseline_independent() {
        // D02: one source uninitialized must not block the other.
        let mut p = Patrol::new();
        let hist = vec![turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE")];
        p.seen[0] = Patrol::frames(Agent::Gpt, &hist);
        p.initialized[0] = true;
        let cur = vec![
            turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE"),
            turn("BRIDGE-BEGIN-MUSE\nnew\nBRIDGE-END-MUSE"),
        ];
        assert_eq!(p.new_frames(Agent::Gpt, &cur), vec!["new".to_string()]);
        assert!(p.new_frames(Agent::Muse, &cur).is_empty());
        let mut s = Snapshot::default();
        assert!(!s.fresh(1000, 5000));
        s.observe(hist, 1000);
        assert!(s.fresh(6000, 5000));
        assert!(!s.fresh(6001, 5000));
        assert_eq!(s.last_changed_at_ms, 1000);
        s.invalidate();
        assert!(!s.fresh(1000, 5000));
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
