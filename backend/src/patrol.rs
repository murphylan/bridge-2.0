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
    baseline: [Vec<String>; 2],
    initialized: bool,
}
impl Patrol {
    pub fn new() -> Self {
        Self {
            interval: Duration::from_secs(5),
            baseline: [vec![], vec![]],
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
            .flat_map(|t| parse_frames(&t.text, from.other().marker()))
            .collect()
    }
    /// Startup baseline: record current frames, forward none.
    pub fn init_baseline(&mut self, gpt: &[Turn], muse: &[Turn]) {
        self.baseline[0] = Self::frames(Agent::Gpt, gpt);
        self.baseline[1] = Self::frames(Agent::Muse, muse);
        self.initialized = true;
    }
    /// New frames beyond baseline (not yet published).
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized {
            return vec![];
        }
        let cur = Self::frames(from, turns);
        let base = &self.baseline[Self::idx(from)];
        cur.iter().skip(base.len()).cloned().collect()
    }
    pub fn advance(&mut self, from: Agent, published: usize) {
        // baseline advances only by successfully published count;
        // caller re-reads turns to extend baseline content
        let i = Self::idx(from);
        for _ in 0..published {
            self.baseline[i].push(String::new());
        }
    }
    pub fn should_ack(outcome: &SendOutcome) -> bool {
        matches!(outcome, SendOutcome::Delivered(_))
    }
    /// One wired tick: heartbeat-driven read via adapters, publish new
    /// frames to channel, advance baseline after publish success.
    pub async fn tick(
        &mut self,
        _hb: &Heartbeat,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
        ch: &Channel,
    ) -> usize {
        let mut published = 0;
        for (agent, turns) in [
            (Agent::Gpt, gpt.read_session().unwrap_or_default()),
            (Agent::Muse, muse.history().unwrap_or_default()),
        ] {
            if !self.initialized {
                continue;
            }
            for body in self.new_frames(agent, &turns) {
                if ch.publish(agent.other().subject(), &body).await.is_ok() {
                    self.advance(agent, 1);
                    published += 1;
                } else {
                    break;
                }
            }
        }
        published
    }
    /// Channel patrol: read-only delivery-state check (consumer exists).
    pub async fn channel_ok(&self, ch: &Channel) -> bool {
        ch.consumer("gpt").await.is_ok() && ch.consumer("muse").await.is_ok()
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
        p.advance(Agent::Gpt, 1);
        assert!(p.new_frames(Agent::Gpt, &cur).is_empty());
        assert!(!Patrol::should_ack(&SendOutcome::Unknown("x".into())));
    }
}
