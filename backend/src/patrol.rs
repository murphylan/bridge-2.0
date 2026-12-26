use crate::channel::Channel;
use crate::gpt_adapter::{parse_frames, GptAdapter, SendOutcome, Turn};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use std::time::Duration;
/// PM dual patrol (0208, F02 D09-D12).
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
    seen: [Vec<String>; 2],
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
    pub fn init_baseline(&mut self, gpt: &[Turn], muse: &[Turn]) {
        for f in Self::frames(Agent::Gpt, gpt) {
            *self.seen[0].entry(f).or_default() += 1;
        }
        for f in Self::frames(Agent::Muse, muse) {
            *self.seen[1].entry(f).or_default() += 1;
        }
        self.initialized = true;
    }
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized {
            return vec![];
        }
        let cur = Self::frames(from, turns);
        let prev = &self.seen[Self::idx(from)];
        let mut best = 0;
        for k in 0..=prev.len().min(cur.len()) {
            if prev[prev.len() - k..] == cur[..k] {
                best = k;
            }
        }
        cur[best..]
            .to_vec()
            .into_iter()
            .filter(|f| match counts.get_mut(f) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .collect()
    }
    pub fn advance(&mut self, from: Agent, body: &str) {
        *self.seen[Self::idx(from)]
            .entry(body.to_string())
            .or_default() += 1;
    }
    pub fn should_ack(outcome: &SendOutcome) -> bool {
        matches!(outcome, SendOutcome::Delivered(_))
    }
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
                    self.advance(agent, &body);
                    published += 1;
                } else {
                    break;
                }
            }
        }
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
    fn baseline_duplicate_and_new() {
        let mut p = Patrol::new();
        let hist = vec![turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE")];
        p.init_baseline(&hist, &[]);
        assert!(p.new_frames(Agent::Gpt, &hist).is_empty());
        let mut cur = hist.clone();
        cur.push(turn("BRIDGE-BEGIN-MUSE\nold\nBRIDGE-END-MUSE"));
        assert_eq!(p.new_frames(Agent::Gpt, &cur), vec!["old".to_string()]);
        p.advance(Agent::Gpt, "old");
        assert!(p.new_frames(Agent::Gpt, &cur).is_empty());
        assert!(!Patrol::should_ack(&SendOutcome::Unknown("x".into())));
    }
}
        let cur = Self::frames(from, turns); let prev = &self.seen[Self::idx(from)]; let mut best = 0; for k in 0..=prev.len().min(cur.len()) { if prev[prev.len()-k..] == cur[..k] { best = k; } } cur[best..].to_vec()