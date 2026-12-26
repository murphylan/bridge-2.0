use crate::channel::{next_body, Channel};
use crate::gpt_adapter::{confirm_delivery, GptAdapter, SendOutcome};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use crate::patrol::Patrol;
use std::collections::HashSet;
pub struct Runtime {
    patrol: Patrol,
    unknown: HashSet<String>,
}
impl Runtime {
    pub fn new() -> Self {
        Self {
            patrol: Patrol::new(),
            unknown: HashSet::new(),
        }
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
        if self.unknown.contains(&body) {
            let delivered = if target == "gpt" {
                gpt.read_session()
                    .map(|t| confirm_delivery(&[], &t, &body))
                    .unwrap_or(false)
            } else {
                muse.history()
                    .map(|t| crate::gpt_adapter::confirm_delivery(&[], &t, &body))
                    .unwrap_or(false)
            };
            if !delivered {
                return false;
            }
            self.unknown.remove(&body);
            return msg.ack().await.is_ok();
        }
        let outcome = if target == "gpt" {
            gpt.send(&body)
        } else {
            muse.send(&body)
        };
        match outcome {
            SendOutcome::Delivered(_) => msg.ack().await.is_ok(),
            SendOutcome::Unknown(_) => {
                self.unknown.insert(body);
                false
            }
            SendOutcome::Failed(_) => false,
        }
    }
}
