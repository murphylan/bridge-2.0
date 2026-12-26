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
        self.seen[0] = Self::frames(Agent::Gpt, gpt);
        self.seen[1] = Self::frames(Agent::Muse, muse);
        self.initialized = true;
    }
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized {
            return vec![];
        }        cur[best..].to_vec()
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
        self.seen[0] = Self::frames(Agent::Gpt, gpt);
        self.seen[1] = Self::frames(Agent::Muse, muse);
        self.initialized = true;
    }
    pub fn new_frames(&self, from: Agent, turns: &[Turn]) -> Vec<String> {
        if !self.initialized {
            return vec![];
        }
