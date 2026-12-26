use crate::channel::Channel;
use crate::gpt_adapter::{parse_frames, GptAdapter, SendOutcome, Turn};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use std::time::Duration;
/// PM dual patrol (0208, F02 D09-D12): Agent patrol discovers new
/// legal frames and publishes to Channel; Channel patrol only checks
/// delivery state. Baseline initialized at startup (no history
/// forwarding), advanced only after successful publish.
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
pub struct Patrol {
    pub interval: Duration,
    seen: [std::collections::HashMap<String, usize>; 2],
    initialized: bool,
}
impl Patrol {
    pub fn new() -> Self {
        Self {
            interval: Duration::from_secs(5),
            seen: [Default::default(), Default::default()],
            initialized: false,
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
    /// Startup baseline: record current frames, forward none.
    pub fn init_baseline(&mut self, gpt: &[Turn], muse: &[Turn]) {
        for f in Self::frames(Agent::Gpt, gpt) {
            *self.seen[0].entry(f).or_default() += 1;
        }
        for f in Self::frames(Agent::Muse, muse) {
            *self.seen[1].entry(f).or_default() += 1;
        }
        self.initialized = true;
    }
    /// New frames beyond baseline (not yet published).
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized {
            if let (Ok(g), Ok(m)) = (gpt.read_session(), muse.history()) {
                self.init_baseline(&g, &m);
            }
        }
        let mut total = 0;
        for _ in 0..ticks {
            if rx.recv().await.is_err() {
                break;
            }
            total += self.tick(hb, gpt, muse, ch).await;
            let _ = self.channel_ok(ch).await;
        }
        total
    }
    /// Channel patrol: read-only delivery-state check (consumer exists).
    pub async fn channel_ok(&self, ch: &Channel) -> bool {
        ch.consumer_info("gpt").await && ch.consumer_info("muse").await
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
    fn baseline_no_history_then_new_frame() {
        let mut p = Patrol::new();
        let hist = vec![turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE")];
        p.init_baseline(&hist, &[]);
        assert!(p.new_frames(Agent::Gpt, &hist).is_empty());
        let mut cur = hist.clone();
        cur.push(turn("BRIDGE-BEGIN-MUSE\nnew\nBRIDGE-END-MUSE"));
        assert_eq!(p.new_frames(Agent::Gpt, &cur), vec!["new".to_string()]);
        p.advance(Agent::Gpt, "new");
        assert!(p.new_frames(Agent::Gpt, &cur).is_empty());
        assert!(!Patrol::should_ack(&SendOutcome::Unknown("x".into())));
    }
}
