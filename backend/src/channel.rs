use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
/// Message Channel (0207): NATS JetStream design (V02/V03).
/// Consumer MUST use max_ack_pending=1 for redelivery FIFO.
/// This module implements the same semantics locally: FIFO queue,
/// file persistence, explicit ack, redelivery of unacked head.
/// Delivery confirmation boundary: ack only after adapter Delivered;
/// Unknown stays unacked and is never resent blindly by channel.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: u64,
    pub to: String,
    pub body: String,
    pub attempts: u32,
}
pub struct Channel {
    path: PathBuf,
    queue: VecDeque<Message>,
    next_id: u64,
}
impl Channel {
    pub fn open(path: PathBuf) -> Self {
        let queue: VecDeque<Message> = fs_read(&path);
        let next_id = queue.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        Self {
            path,
            queue,
            next_id,
        }
    }
    fn persist(&self) {
        if let Some(p) = self.path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let tmp = self.path.with_extension("tmp");
        let _ = std::fs::write(&tmp, serde_json::to_string(&self.queue).unwrap_or_default());
        let _ = std::fs::rename(&tmp, &self.path);
    }
    pub fn publish(&mut self, to: &str, body: &str) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.queue.push_back(Message {
            id,
            to: to.into(),
            body: body.into(),
            attempts: 0,
        });
        self.persist();
        id
    }
    pub fn peek(&mut self) -> Option<Message> {
        let m = self.queue.front_mut()?;
        m.attempts += 1;
        let out = m.clone();
        self.persist();
        Some(out)
    }
    pub fn ack(&mut self, id: u64) -> bool {
        if self.queue.front().map(|m| m.id) == Some(id) {
            self.queue.pop_front();
            self.persist();
            true
        } else {
            false
        }
    }
    pub fn len(&self) -> usize {
        self.queue.len()
    }
}
fn fs_read(path: &PathBuf) -> VecDeque<Message> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
pub const MAX_ACK_PENDING: usize = 1;
#[cfg(test)]
mod tests {
    use super::*;
    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!("ch-{}.json", std::process::id()))
    }
    #[test]
    fn fifo_ack_redelivery_persist() {
        let p = tmp();
        let _ = std::fs::remove_file(&p);
        let mut c = Channel::open(p.clone());
        c.publish("GPT", "a");
        c.publish("MUSE", "b");
        assert_eq!(c.peek().unwrap().body, "a");
        assert_eq!(c.peek().unwrap().attempts, 2); // redelivery of unacked head
        assert!(!c.ack(999));
        assert!(c.ack(1));
        let c2 = Channel::open(p.clone());
        assert_eq!(c2.len(), 1);
        assert_eq!(MAX_ACK_PENDING, 1);
        let _ = std::fs::remove_file(&p);
    }
}
