use crate::channel::{next_body, Channel};
use crate::gpt_adapter::{GptAdapter, SendOutcome};
use crate::heartbeat::Heartbeat;
use crate::muse_adapter::MuseAdapter;
use crate::patrol::Patrol;
/// 0210 integration wiring: Heartbeat + Patrol + Channel consume, ACK only after Delivered.
pub async fn run_ticks(
    hb: &Heartbeat,
    gpt: &GptAdapter,
    muse: &MuseAdapter,
    ch: &Channel,
    ticks: usize,
) -> usize {
    let mut patrol = Patrol::new();
    patrol.run(hb, gpt, muse, ch, ticks).await
}
pub async fn deliver_one(ch: &Channel, target: &str, gpt: &GptAdapter, muse: &MuseAdapter) -> bool {
    let Ok(mut consumer) = ch.consumer(target).await else {
        return false;
    };
    let Some((body, msg)) = next_body(&mut consumer).await else {
        return false;
    };
    let outcome = if target == "gpt" {
        gpt.send(&body)
    } else {
        muse.send(&body)
    };
    if Patrol::should_ack(&outcome) {
        let _ = msg.ack().await;
        true
    } else {
        false
    }
}
