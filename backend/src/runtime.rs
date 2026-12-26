
use crate::channel::{next_body, Channel};
use crate::gpt_adapter::{confirm_delivery, GptAdapter, SendOutcome, Turn};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use crate::nudge::Nudge;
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
    load_failed: bool,
    nudges: std::collections::HashMap<String, Nudge>,
}
impl Runtime {
    pub fn new() -> Self {
        let state_file = std::env::var("BRIDGE_STATE_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("bridge-delivery-state.txt"));
        let mut states = HashMap::new();
        let mut load_failed = false;
        match std::fs::read_to_string(&state_file) {
            Ok(content) => {
                for line in content.lines() {
                    let mut p = line.splitn(2, '\t');
                    match (p.next(), p.next()) {
                        (Some(k), Some("delivered")) => {
                            states.insert(k.to_string(), State::Delivered);
                        }
                        (Some(k), Some(v)) if v.starts_with("unknown:") => {
                            match serde_json::from_str::<Vec<(String, String)>>(&v[8..]) {
                                Ok(pairs) => {
                                    states.insert(
                                        k.to_string(),
                                        State::Unknown(
                                            pairs
                                                .into_iter()
                                                .map(|(role, text)| Turn { role, text })
                                                .collect(),
                                        ),
                                    );
                                }
                                Err(_) => {
                                    load_failed = true;
                                }
                            }
                        }
                        _ => {
                            load_failed = true;
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                load_failed = true;
            }
        }
        Self {
            patrol: Patrol::new(),
            states,
            state_file,
            load_failed,
            nudges: std::collections::HashMap::new(),
        }
    }
    fn persist(&self) -> bool {
        let mut out = String::new();
        for (k, v) in &self.states {
            match v {
                State::Delivered => out.push_str(&format!("{k}\tdelivered\n")),
                State::Unknown(before) => {
                    let pairs: Vec<(String, String)> = before
                        .iter()
                        .map(|t| (t.role.clone(), t.text.clone()))
                        .collect();
                    let enc = serde_json::to_string(&pairs).unwrap_or_default();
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
        let n = let n = self.patrol.run(hb, gpt, muse, ch, ticks).await; self.maybe_nudge("gpt", gpt, muse).await; self.maybe_nudge("muse", gpt, muse).await; n; self.maybe_nudge("gpt", gpt, muse).await; self.maybe_nudge("muse", gpt, muse).await; n
    }
    pub async fn maybe_nudge(&mut self, target: &str, gpt: &GptAdapter, muse: &MuseAdapter) -> bool {
        let turns = if target == "gpt" { gpt.read_session() } else { muse.history() };
        let turns = match turns { Ok(t) => t, Err(_) => return false };
        let fp = turns.iter().map(|t| format!("{}:{}", t.role, t.text)).collect::<Vec<_>>().join("\n");
        let n = self.nudges.entry(target.to_string()).or_insert_with(Nudge::new);
        n.observe(&fp, std::time::Instant::now());
        let unknown = self.states.iter().any(|(k, s)| k.starts_with(target) && matches!(s, State::Unknown(_)));
        if n.should_nudge(std::time::Instant::now(), false, false, unknown) {
            let outcome = if target == "gpt" { gpt.send("继续") } else { muse.send("继续") };
            n.mark(std::time::Instant::now());
            matches!(outcome, SendOutcome::Delivered(_))
        } else { false }
    }
    pub async fn maybe_nudge(&mut self, target: &str, gpt: &GptAdapter, muse: &MuseAdapter) -> bool {
        let turns = if target == "gpt" { gpt.read_session() } else { muse.history() };
        let turns = match turns { Ok(t) => t, Err(_) => return false };
        let fp = turns.iter().map(|t| format!("{}:{}", t.role, t.text)).collect::<Vec<_>>().join("\n");
        let n = self.nudges.entry(target.to_string()).or_insert_with(Nudge::new);
        n.observe(&fp, std::time::Instant::now());
        let unknown = self.states.iter().any(|(k, s)| k.starts_with(target) && matches!(s, State::Unknown(_)));
        if n.should_nudge(std::time::Instant::now(), false, false, unknown) {
            let outcome = if target == "gpt" { gpt.send("继续") } else { muse.send("继续") };
            n.mark(std::time::Instant::now());
            matches!(outcome, SendOutcome::Delivered(_))
        } else { false }
    }
    pub async fn deliver_one(
        &mut self,
        ch: &Channel,
        target: &str,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
    ) -> bool {
        if self.load_failed {
            return false;
        }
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
        match rt2.states.get("gpt:1") {
            Some(State::Unknown(turns)) => {
                assert_eq!(turns.len(), 1);
                assert_eq!(turns[0].role, "user");
                assert_eq!(turns[0].text, "x");
                assert!(!confirm_delivery(turns, turns, "x"));
            }
            _ => panic!("unknown not restored"),
        }
        assert!(matches!(rt2.states.get("muse:2"), Some(State::Delivered)));
    }
}
    pub async fn deliver_one(
        &mut self,
        ch: &Channel,
        target: &str,
        gpt: &GptAdapter,
        muse: &MuseAdapter,
    ) -> bool {
        if self.load_failed {
            return false;
        }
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
        match rt2.states.get("gpt:1") {
            Some(State::Unknown(turns)) => {
                assert_eq!(turns.len(), 1);
                assert_eq!(turns[0].role, "user");
                assert_eq!(turns[0].text, "x");
                assert!(!confirm_delivery(turns, turns, "x"));
            }
            _ => panic!("unknown not restored"),
        }
        assert!(matches!(rt2.states.get("muse:2"), Some(State::Delivered)));
    }
}
