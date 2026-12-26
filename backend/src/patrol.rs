use crate::gpt_adapter::SendOutcome;
use std::time::Duration;
/// PM dual patrol (0208): observe GPT and Muse, forward new
/// marked messages via Channel/Adapters, nudge on idle.
/// Reuses Heartbeat interval, Adapter SendOutcome, Channel.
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
}
pub struct Patrol {
    pub interval: Duration,
    pub idle_nudge: Duration,
    last_seen: [Option<String>; 2],
    idle_ticks: [u32; 2],
}
impl Patrol {
    pub fn new() -> Self {
        Self {
            interval: Duration::from_secs(5),
            idle_nudge: Duration::from_secs(30),
            last_seen: [None, None],
            idle_ticks: [0, 0],
        }
    }
    fn idx(a: Agent) -> usize {
        match a {
            Agent::Gpt => 0,
            Agent::Muse => 1,
        }
    }
    /// Returns Some(body) to forward when a new marked message appears.
    pub fn observe(&mut self, from: Agent, latest: Option<&str>) -> Option<String> {
        let i = Self::idx(from);
        match latest {
            Some(body) if self.last_seen[i].as_deref() != Some(body) => {
                self.last_seen[i] = Some(body.to_string());
                self.idle_ticks[i] = 0;
                Some(body.to_string())
            }
            _ => {
                self.idle_ticks[i] += 1;
                None
            }
        }
    }
    pub fn should_nudge(&self, a: Agent) -> bool {
        self.idle_ticks[Self::idx(a)] as u64 * self.interval.as_secs() >= self.idle_nudge.as_secs()
    }
    /// ACK channel message only on Delivered; Unknown never resend.
    pub fn should_ack(outcome: &SendOutcome) -> bool {
        matches!(outcome, SendOutcome::Delivered(_))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dual_observe_dedup_nudge_ack() {
        let mut p = Patrol::new();
        assert_eq!(p.observe(Agent::Gpt, Some("hi")).as_deref(), Some("hi"));
        assert!(p.observe(Agent::Gpt, Some("hi")).is_none());
        assert_eq!(p.observe(Agent::Muse, Some("yo")).as_deref(), Some("yo"));
        for _ in 0..6 {
            p.observe(Agent::Gpt, Some("hi"));
        }
        assert!(p.should_nudge(Agent::Gpt));
        assert!(!Patrol::should_ack(&SendOutcome::Unknown {
            echo_proof: None
        }));
    }
}
