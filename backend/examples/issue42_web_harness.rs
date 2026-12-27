//! Issue42 G3 isolated browser harness: real router + real Channel
//! against isolated NATS, seeded taken/untaken messages. Never
//! production: requires ISSUE42_ISOLATED=1 and refuses port 14222.
use bridge_backend::api::{router, ApiState};
use bridge_backend::channel::Channel;
use bridge_backend::runtime::Runtime;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    assert_eq!(std::env::var("ISSUE42_ISOLATED").as_deref(), Ok("1"));
    let url = std::env::var("ISSUE42_NATS_URL").expect("ISSUE42_NATS_URL");
    assert!(!url.contains(":14222"), "refuse production NATS");
    let port: u16 = std::env::var("ISSUE42_HARNESS_PORT")
        .unwrap_or_else(|_| "18766".into())
        .parse()
        .unwrap();
    let ch = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_WEB", None).await.unwrap());
    let gpt = ch.consumer("gpt").await.unwrap();
    let muse = ch.consumer("muse").await.unwrap();
    ch.publish("gpt", "hist-gpt").await.unwrap();
    ch.publish("muse", "hist-muse").await.unwrap();
    for (t, c) in [("gpt", &gpt), ("muse", &muse)] {
        let (_, m) = ch.fetch_next(t, c).await.unwrap().expect("hist");
        m.double_ack().await.unwrap();
    }
    ch.publish("gpt", "taken-gpt").await.unwrap();
    let (body, _taken) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("taken");
    assert_eq!(body, "taken-gpt");
    ch.publish("gpt", "stale-gpt").await.unwrap();
    ch.publish("muse", "stale-muse-1").await.unwrap();
    ch.publish("muse", "stale-muse-2").await.unwrap();
    println!("seeded taken=1 untaken=3");
    let slot = Arc::new(std::sync::RwLock::new(Some(ch)));
    let state = ApiState {
        factory: None,
        token: Some("test-token".into()),
        telemetry: None,
        heartbeat: None,
        heartbeat_secs: 5,
        system: None,
        channel: slot,
        shell: Default::default(),
        runtime: Some(Arc::new(Runtime::from_state_file(
            std::env::temp_dir().join("issue42-web-harness-state.txt"),
        ))),
    };
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    println!("harness listening 127.0.0.1:{port}");
    axum::serve(listener, router(state)).await.unwrap();
}
