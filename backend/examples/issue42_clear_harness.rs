//! Issue42 G1 process-restart harness (isolated only).
//! MODE=seed-clear: seed, start clear (fault proxy may hold delete),
//!   then sleep so the runner can kill the process mid-unresolved.
//! MODE=verify: reload marker from state file, other-direction
//!   FIFO/ACK, deliver check, user re-clear, marker readback.
use bridge_backend::channel::{Channel, ClearHooks};
use bridge_backend::gpt_adapter::GptAdapter;
use bridge_backend::muse_adapter::MuseAdapter;
use bridge_backend::patrol::Snapshot;
use bridge_backend::runtime::Runtime;
use std::sync::Arc;
use std::time::Duration;

fn hooks(rt: Arc<Runtime>) -> ClearHooks {
    let (r1, r2, r3, r4) = (rt.clone(), rt.clone(), rt.clone(), rt);
    ClearHooks {
        local_max: Arc::new(move |t: &str| r1.max_local_seq(t)),
        record_intent: Arc::new(move |t, seq, stream, created| {
            r2.record_clear_intent(t, seq, stream, created)
        }),
        resolve_intent: Arc::new(move |t, seq, stream, created| {
            r3.resolve_clear_intent(t, seq, stream, created)
        }),
        pending_intents: Arc::new(move || r4.pending_clear_intents()),
    }
}

#[tokio::main]
async fn main() {
    assert_eq!(std::env::var("ISSUE42_ISOLATED").as_deref(), Ok("1"));
    let url = std::env::var("ISSUE42_NATS_URL").expect("ISSUE42_NATS_URL");
    assert!(!url.contains(":14222"), "refuse production NATS");
    let stream = std::env::var("ISSUE42_STREAM").unwrap_or_else(|_| "AGENT_CLEAR_PROC".into());
    let state = std::env::var("ISSUE42_STATE").expect("ISSUE42_STATE");
    let mode = std::env::var("ISSUE42_MODE").expect("ISSUE42_MODE");
    let rt = Arc::new(Runtime::from_state_file(state.into()));
    let ch = Arc::new(Channel::connect_stream(&url, &stream, None).await.unwrap());
    let gpt = ch.consumer("gpt").await.unwrap();
    let muse = ch.consumer("muse").await.unwrap();
    match mode.as_str() {
        "seed-clear" => {
            ch.publish("gpt", "hist-gpt").await.unwrap();
            ch.publish("muse", "hist-muse").await.unwrap();
            for (t, c) in [("gpt", &gpt), ("muse", &muse)] {
                let (_, m) = ch.fetch_next(t, c).await.unwrap().expect("hist");
                m.double_ack().await.unwrap();
            }
            ch.publish("gpt", "candidate-proc").await.unwrap();
            ch.publish("muse", "muse-other").await.unwrap();
            println!("seeded candidate-proc muse-other");
            let rep = ch
                .clear_pending_with(hooks(rt.clone()), Duration::from_millis(1200))
                .await;
            println!("clear report {rep:?}");
            println!("markers {:?}", rt.pending_clear_intents());
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        "verify" => {
            println!("markers recovered {:?}", rt.pending_clear_intents());
            assert_eq!(rt.pending_clear_intents().unwrap().len(), 1);
            ch.publish("muse", "muse-other").await.unwrap();
            let (body, m) = ch.fetch_next("muse", &muse).await.unwrap().expect("muse-other");
            assert_eq!(body, "muse-other");
            m.double_ack().await.unwrap();
            println!("other direction FIFO/ACK ok");
            let snap = Arc::new(std::sync::Mutex::new(Snapshot::default()));
            let result = rt
                .deliver_one(
                    &ch,
                    "gpt",
                    &Arc::new(GptAdapter::from_env()),
                    &Arc::new(MuseAdapter::from_env()),
                    &snap,
                    5000,
                )
                .await;
            println!("deliver gpt after restart {result:?}");
            let rep = ch.clear_pending(hooks(rt.clone())).await;
            println!("re-clear {rep:?}");
            println!("markers after {:?}", rt.pending_clear_intents());
            assert!(rt.pending_clear_intents().unwrap().is_empty());
            println!("PASS process restart recovery");
        }
        other => panic!("unknown mode {other}"),
    }
}
