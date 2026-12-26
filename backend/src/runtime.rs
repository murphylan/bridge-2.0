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
                    } else if let Some(n) = v.strip_prefix("unknown:") {
                        let count: usize = n.parse().unwrap_or(0);
                        states.insert(
                            k.to_string(),
                            State::Unknown(vec![
                                Turn {
                                    role: "user".into(),
                                    text: "\u{0}baseline".into()
                                };
                                count
                            ]),
                        );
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
            match v {
                State::Delivered => out.push_str(&format!("{k}\tdelivered\n")),
                State::Unknown(before) => {
                    let enc = before
                        .iter()
                        .map(|t| {
                            format!(
                                "{}:{}",
                                t.role,
                                t.text
                                    .replace('\\', "\\\\")
                                    .replace('\n', "\\n")
                                    .replace('\t', "\\t")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\u{1f}");
                    out.push_str(&format!("{k}\tunknown:{enc}\n"));
                }
            }
        }
        let tmp = self.state_file.with_extension("tmp");
        std::fs::write(&tmp, out).is_ok() && std::fs::rename(&tmp, &self.state_file).is_ok()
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
        let Ok(consumer) = ch.consumer(target).await else {
            return false;
        };
        let Some((body, msg)) = next_body(&consumer).await else {
            return false;
        };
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
                let Ok(after) = (if target == "gpt" {
                    gpt.read_session().map_err(|e| e.to_string())
                } else {
                    muse.history()
                }) else {
                    return false;
                };
                if confirm_delivery(&before, &after, &body) {
                    self.states.insert(id.clone(), State::Delivered);
                    if !self.persist() {
                        return false;
                    }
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
                let Ok(before) = (if target == "gpt" {
                    gpt.read_session().map_err(|e| e.to_string())
                } else {
                    muse.history()
                }) else {
                    return false;
                };
                self.states
                    .insert(id.clone(), State::Unknown(before.clone()));
                if !self.persist() {
                    self.states.remove(&id);
                    return false;
                }
                let outcome = if target == "gpt" {
                    gpt.send(&body)
                } else {
                    muse.send(&body)
                };
                match outcome {
                    SendOutcome::Delivered(_) => {
                        self.states.insert(id.clone(), State::Delivered);
                        if !self.persist() {
                            return false;
                        }
                        if msg.ack().await.is_ok() {
                            self.states.remove(&id);
                            self.persist();
                            true
                        } else {
                            false
                        }
                    }
                    SendOutcome::Unknown(_) => {
                        self.persist();
                        false
                    }
                    SendOutcome::Failed(_) => {
                        self.states.remove(&id);
                        self.persist();
                        false
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persist_unknown_and_delivered_reload() {
        let dir = std::env::temp_dir().join(format!("bridge-state-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("state.txt");
        std::env::set_var("BRIDGE_STATE_FILE", &file);
        let mut rt = Runtime::new();
        rt.states.insert(
            "gpt:1".into(),
            State::Unknown(vec![Turn {
                role: "user".into(),
                text: "x".into(),
            }]),
        );
        rt.states.insert("muse:2".into(), State::Delivered);
        assert!(rt.persist());
        let rt2 = Runtime::new();
        assert!(matches!(rt2.states.get("gpt:1"), Some(State::Unknown(_))));
        assert!(matches!(rt2.states.get("muse:2"), Some(State::Delivered)));
    }
}
