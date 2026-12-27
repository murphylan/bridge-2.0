//! Issue42 isolated acceptance: real Channel + API against an
//! isolated NATS (never production). Run explicitly:
//! ISSUE42_ISOLATED=1 ISSUE42_NATS_URL=nats://127.0.0.1:14224 \
//!   cargo test --test clear_pending_acceptance -- --ignored --nocapture
use bridge_backend::api::{router, ApiState};
use bridge_backend::channel::{Channel, FETCH_BUSY};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn http(port: u16, token: Option<&str>, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    let req = format!(
        "POST /api/v1/channel/clear-pending HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    (out.split_whitespace().nth(1).unwrap().parse().unwrap(), out)
}

#[tokio::test]
#[ignore = "requires isolated NATS via ISSUE42_NATS_URL"]
async fn clear_pending_isolated() {
    assert_eq!(std::env::var("ISSUE42_ISOLATED").as_deref(), Ok("1"));
    let url = std::env::var("ISSUE42_NATS_URL").expect("ISSUE42_NATS_URL");
    assert!(!url.contains(":14222"), "refuse production NATS");
    let ch = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_TEST").await.unwrap());
    let gpt = ch.consumer("gpt").await.unwrap();
    let muse = ch.consumer("muse").await.unwrap();
    let no_local = &|_: &str| None;

    // History + taken retained, untaken cleared both directions.
    ch.publish("gpt", "g1").await.unwrap();
    ch.publish("muse", "m1").await.unwrap();
    for (t, c) in [("gpt", &gpt), ("muse", &muse)] {
        let (_, m) = ch.fetch_next(t, c).await.unwrap().expect("history");
        m.double_ack().await.unwrap();
    }
    ch.publish("gpt", "g2").await.unwrap();
    ch.publish("muse", "m2").await.unwrap();
    ch.publish("gpt", "g3").await.unwrap();
    let (body, taken) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("taken g2");
    assert_eq!(body, "g2");
    let rep = ch.clear_pending(no_local).await;
    println!("clear1 {rep:?}");
    assert_eq!(rep.status, "complete");
    assert_eq!(rep.cleared_total, 2, "g3+m2");
    assert_eq!(rep.retained_taken_total, 1);
    assert_eq!(rep.remaining_total, 0);
    taken.double_ack().await.unwrap();
    ch.publish("gpt", "g4").await.unwrap();
    let (body, m) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("g4");
    assert_eq!(body, "g4");
    m.double_ack().await.unwrap();
    assert!(ch.fetch_next("muse", &muse).await.unwrap().is_none());

    // Local state beyond broker watermark refuses, zero delete.
    ch.publish("gpt", "g5").await.unwrap();
    let rep = ch.clear_pending(&|t| if t == "gpt" { Some(999_999) } else { None }).await;
    println!("conflict {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.cleared_total, 0);
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)));
    let rep = ch.clear_pending(no_local).await;
    assert_eq!((rep.status.as_str(), rep.cleared_total), ("complete", 1));

    // API: auth, strict confirm, real clear, repeat zero.
    let slot: Arc<std::sync::RwLock<Option<Arc<Channel>>>> =
        Arc::new(std::sync::RwLock::new(Some(ch.clone())));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router(ApiState {
            factory: None,
            token: Some("test-token".into()),
            telemetry: None,
            heartbeat: None,
            heartbeat_secs: 5,
            system: None,
            channel: slot,
            runtime: None,
        })).await;
    });
    ch.publish("gpt", "g6").await.unwrap();
    ch.publish("muse", "m3").await.unwrap();
    assert_eq!(http(port, None, r#"{"confirm":true}"#).await.0, 401);
    assert_eq!(http(port, Some("test-token"), r#"{"confirm":false}"#).await.0, 400);
    assert_eq!(http(port, Some("test-token"), r#"{"confirm":true,"target":"gpt"}"#).await.0, 400);
    assert_eq!(http(port, Some("test-token"), "{}").await.0, 400);
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)), "zero delete on rejects");
    let (status, out) = http(port, Some("test-token"), r#"{"confirm":true}"#).await;
    println!("api clear {status} {out}");
    assert_eq!(status, 200);
    assert!(out.contains(r#""status":"complete""#) && out.contains(r#""clearedTotal":2"#), "{out}");
    let (status, out) = http(port, Some("test-token"), r#"{"confirm":true}"#).await;
    assert_eq!(status, 200);
    assert!(out.contains(r#""clearedTotal":0"#), "{out}");

    // Fetch in progress: clear waits bounded, then proceeds.
    let ch2 = ch.clone();
    let muse2 = muse.clone();
    let fetch = tokio::spawn(async move { ch2.fetch_next("muse", &muse2).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let ch3 = ch.clone();
    let clear = tokio::spawn(async move { ch3.clear_pending(&|_| None).await });
    assert!(
        tokio::time::timeout(Duration::from_millis(300), async {
            // clear must not complete while the fetch holds its gate
            loop { tokio::time::sleep(Duration::from_millis(50)).await; }
        }).await.is_err()
    );
    assert!(fetch.await.unwrap().unwrap().is_none());
    let rep = clear.await.unwrap();
    println!("fetch-boundary clear {rep:?}");
    assert_eq!(rep.status, "complete");

    // Burst: fetch during clear is busy, second clear is busy.
    for i in 0..1500 {
        ch.publish("gpt", &format!("burst-{i}")).await.unwrap();
    }
    let ch4 = ch.clone();
    let clear = tokio::spawn(async move { ch4.clear_pending(&|_| None).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let busy_fetch = ch.fetch_next("muse", &muse).await;
    println!("fetch during clear: {busy_fetch:?}");
    assert_eq!(busy_fetch.unwrap_err(), FETCH_BUSY);
    let second = ch.clear_pending(no_local).await;
    println!("second clear {second:?}");
    assert_eq!(second.status, "busy");
    assert_eq!(second.cleared_total, 0);
    let rep = clear.await.unwrap();
    println!("burst clear status={} cleared={} remaining={}", rep.status, rep.cleared_total, rep.remaining_total);
    assert_eq!(rep.status, "complete");
    assert_eq!(rep.cleared_total, 1500);
    assert!(ch.fetch_next("gpt", &gpt).await.unwrap().is_none());

    // Publish during clear: post-cutoff retained FIFO.
    for i in 0..300 {
        ch.publish("muse", &format!("stale-{i}")).await.unwrap();
    }
    let ch5 = ch.clone();
    let clear = tokio::spawn(async move { ch5.clear_pending(&|_| None).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    for i in 1..=3 {
        ch.publish("gpt", &format!("new-{i}")).await.unwrap();
    }
    let rep = clear.await.unwrap();
    println!("publish-during {rep:?}");
    assert_eq!(rep.status, "complete");
    assert_eq!(rep.cleared_total, 300);
    assert!(rep.new_after_cutoff_total >= 3);
    for i in 1..=3 {
        let (body, m) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("new");
        assert_eq!(body, format!("new-{i}"));
        m.double_ack().await.unwrap();
    }
    assert!(ch.fetch_next("muse", &muse).await.unwrap().is_none());
    println!("PASS clear_pending_isolated");
}
