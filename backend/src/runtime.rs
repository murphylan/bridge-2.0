use crate::channel::{next_body, Channel};
use crate::gpt_adapter::{confirm_delivery, GptAdapter, SendOutcome, Turn};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use crate::patrol::Patrol;
use std::collections::HashMap;
use std::path::PathBuf;
#[derive(Clone)]
enum State {
    Unknown(Vec<Turn>),
    Delivered,
}
pub struct Runtime {
    patrol: Patrol,
    states: HashMap<String, State>,
    state_file: PathBuf,
}
impl Runtime {
    pub fn new() -> Self {
        let state_file = std::env::var("BRIDGE_STATE_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("bridge-delivery-state.txt"));
        let mut states = HashMap::new();
        if let Ok(s) = std::fs::read_to_string(&state_file) {
            for line in s.lines() {
                let mut p = line.splitn(2, '\t');
                if let (Some(k), Some(v)) = (p.next(), p.next()) {
                    if v == "delivered" {
                        states.insert(k.to_string(), State::Delivered);
                    }
                }
            }
        }
        Self {
            patrol: Patrol::new(),
            states,
            state_file,
        }
    }
    fn persist(&self) -> bool {
        let mut out = String::new();
        for (k, v) in &self.states {
            if matches!(v, State::Delivered) {
                out.push_str(&format!("{k}\tdelivered\n"));
            }
        }
        std::fs::write(&self.state_file, out).is_ok()
    }
    pub async fn run_ticks(
        &mut self,
        hb: &Heartbeat,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
        ch: &Channel,
        ticks: usize,
    ) -> usize {
        self.patrol.run(hb, gpt, muse, ch, ticks).await
    }
    pub async fn deliver_one(
        &mut self,
        ch: &Channel,
        target: &str,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
    ) -> bool {
        let Ok(mut consumer) = ch.consumer(target).await else {
            return false;
        };
        let Some((body, msg)) = next_body(&mut consumer).await else {
            return false;
        };
        let id = msg
            .info()
            .map(|i| format!("{}:{}", target, i.stream_sequence));
        let Ok(info) = msg.info() else { return false };
        let id = format!("{}:{}", target, info.stream_sequence);
        match self.states.get(&id).cloned() {
            Some(State::Delivered) => {
                if msg.ack().await.is_ok() {
                    self.states.remove(&id);
                    self.persist();
                    true
                } else {
                    false
                }
            }
            Some(State::Unknown(before)) => {
                let after = if target == "gpt" {
                    gpt.read_session().unwrap_or_default()
                } else {
                    muse.history().unwrap_or_default()
                };
                if confirm_delivery(&before, &after, &body) {
                    self.states.insert(id.clone(), State::Delivered);
                    self.persist();
                    if msg.ack().await.is_ok() {
                        self.states.remove(&id);
                        self.persist();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            None => {
                let before = if target == "gpt" {
                    gpt.read_session().unwrap_or_default()
                } else {
                    muse.history().unwrap_or_default()
                };
                let outcome = if target == "gpt" {
                    gpt.send(&body)
                } else {
                    muse.send(&body)
                };
                match outcome {
                    SendOutcome::Delivered(_) => {
                        self.states.insert(id.clone(), State::Delivered);
                        self.persist();
                        if msg.ack().await.is_ok() {
                            self.states.remove(&id);
                            self.persist();
                            true
                        } else {
                            false
                        }
                    }
                    SendOutcome::Unknown(_) => {
                        self.states.insert(id, State::Unknown(before));
                        false
                    }
                    SendOutcome::Failed(_) => false,
                }
            }
        }
    }
}
