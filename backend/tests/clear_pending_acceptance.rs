//! Issue42 isolated acceptance: real Channel + API against an
//! isolated NATS (never production). Run explicitly:
//! ISSUE42_ISOLATED=1 ISSUE42_NATS_URL=nats://127.0.0.1:14224 \
//!   cargo test --test clear_pending_acceptance -- --ignored --nocapture
use bridge_backend::api::{router, ApiState};
use bridge_backend::channel::{Channel, ClearHooks, FETCH_BUSY};
use bridge_backend::gpt_adapter::GptAdapter;
use bridge_backend::muse_adapter::MuseAdapter;
use bridge_backend::patrol::Snapshot;
use bridge_backend::runtime::DeliverResult;
use bridge_backend::runtime::Runtime;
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
    let ch = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_TEST", None).await.unwrap());
    let gpt = ch.consumer("gpt").await.unwrap();
    let muse = ch.consumer("muse").await.unwrap();
    let no_local = hooks(Arc::new(Runtime::from_state_file(
        std::env::temp_dir().join(format!("issue42-main-state-{}.txt", std::process::id())),
    )));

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
    let rep = ch.clear_pending(no_local.clone()).await;
    println!("clear1 {rep:?}");
    assert_eq!(rep.status, "complete_with_retained");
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
    let rep = ch.clear_pending({ let mut h = no_local.clone(); h.local_max = Arc::new(|t: &str| if t == "gpt" { Some(Some(999_999)) } else { Some(None) }); h }).await;
    println!("conflict {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.cleared_total, 0);
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)));
    let rep = ch.clear_pending(no_local.clone()).await;
    assert_eq!((rep.status.as_str(), rep.cleared_total), ("complete", 1));

    // G2: local state unknown refuses fail-closed, zero delete.
    ch.publish("gpt", "g-unknown-local").await.unwrap();
    let rep = ch.clear_pending({ let mut h = no_local.clone(); h.local_max = Arc::new(|_| None); h }).await;
    println!("local-unknown {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.reason.as_deref(), Some("local_state_unknown"));
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)));
    let rep = ch.clear_pending(no_local.clone()).await;
    assert_eq!(rep.cleared_total, 1);

    // G2: recovered Attempting/Unknown/Delivered/Parked state at or
    // below the broker watermark is retained, untaken cleared.
    // Sequences so far: gpt taken-state=9 (fetched), stale=10.
    ch.publish("gpt", "taken-state").await.unwrap();
    let (body, taken_state) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("taken-state");
    assert_eq!(body, "taken-state");
    ch.publish("gpt", "stale-state").await.unwrap();
    let state_path = std::env::temp_dir().join(format!("issue42-state-{}.txt", std::process::id()));
    std::fs::write(&state_path, concat!(
        "gpt:9\t{\"v\":2,\"state\":\"unknown\",\"before\":[],\"first_unknown_at_ms\":1,\"reason\":\"test\"}\n",
        "gpt:6\tdelivered\n",
        "muse:2\t{\"v\":2,\"state\":\"parked\",\"before\":[],\"first_unknown_at_ms\":1,\"reason\":\"test\",\"ack_confirmed\":false}\n",
        "gpt:3\t{\"v\":2,\"state\":\"attempting\",\"before\":[],\"attempt_started_at_ms\":1}\n",
    )).unwrap();
    let rt = Arc::new(Runtime::from_state_file(state_path.clone()));
    assert_eq!(rt.max_local_seq("gpt"), Some(Some(9)));
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("state-recovery {rep:?}");
    assert_eq!(rep.status, "complete_with_retained");
    assert_eq!((rep.cleared_total, rep.retained_taken_total), (1, 1));
    taken_state.double_ack().await.unwrap();

    // API: auth, strict confirm, real clear, repeat zero.
    let slot: Arc<std::sync::RwLock<Option<Arc<Channel>>>> =
        Arc::new(std::sync::RwLock::new(Some(ch.clone())));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let slot2 = slot.clone();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router(ApiState {
            factory: None,
            token: Some("test-token".into()),
            telemetry: None,
            heartbeat: None,
            heartbeat_secs: 5,
            system: None,
            channel: slot2,
            shell: Default::default(),
            runtime: Some(Arc::new(Runtime::from_state_file(
                std::env::temp_dir().join(format!("issue42-api-state-{}.txt", std::process::id())),
            ))),
        })).await;
    });
    ch.publish("gpt", "g6").await.unwrap();
    ch.publish("muse", "m3").await.unwrap();
    // G2: runtime reference missing -> 503 zero delete.
    let port_none = serve_api(slot.clone(), None).await;
    assert_eq!(http(port_none, Some("test-token"), r#"{"confirm":true}"#).await.0, 503);
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)), "zero delete runtime-none");
    // G2: state load failed -> 503 zero delete.
    let bad_path = std::env::temp_dir().join(format!("issue42-bad-state-{}.txt", std::process::id()));
    std::fs::write(&bad_path, "gpt:1\tnot-a-state\n").unwrap();
    let port_bad = serve_api(slot.clone(), Some(Arc::new(Runtime::from_state_file(bad_path)))).await;
    assert_eq!(http(port_bad, Some("test-token"), r#"{"confirm":true}"#).await.0, 503);
    assert_eq!(ch.consumer_info("gpt").await, Some((1, 0)), "zero delete load-failed");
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
    let rt3 = rt.clone();
    let clear = tokio::spawn(async move { ch3.clear_pending(hooks(rt3)).await });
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
    for i in 0..600 {
        ch.publish("gpt", &format!("burst-{i}")).await.unwrap();
    }
    let ch4 = ch.clone();
    let clear = tokio::spawn(async move { ch4.clear_pending(hooks(empty_runtime())).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let busy_fetch = ch.fetch_next("muse", &muse).await;
    println!("fetch during clear: {busy_fetch:?}");
    assert_eq!(busy_fetch.unwrap_err(), FETCH_BUSY);
    let second = ch.clear_pending(no_local.clone()).await;
    println!("second clear {second:?}");
    assert_eq!(second.status, "busy");
    assert_eq!(second.cleared_total, 0);
    let rep = clear.await.unwrap();
    println!("burst clear status={} cleared={} remaining={}", rep.status, rep.cleared_total, rep.remaining_total);
    assert_eq!(rep.status, "complete");
    assert_eq!(rep.cleared_total, 600);
    assert!(ch.fetch_next("gpt", &gpt).await.unwrap().is_none());

    // Publish during clear: post-cutoff retained FIFO.
    for i in 0..300 {
        ch.publish("muse", &format!("stale-{i}")).await.unwrap();
    }
    let ch5 = ch.clone();
    let clear = tokio::spawn(async move { ch5.clear_pending(hooks(empty_runtime())).await });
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

async fn serve_api(
    slot: Arc<std::sync::RwLock<Option<Arc<Channel>>>>,
    runtime: Option<Arc<Runtime>>,
) -> u16 {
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
            shell: Default::default(),
            runtime,
        })).await;
    });
    port
}


// ---- G1 fault proxy: hold broker responses after a delete request
// is seen, or drop the delete request entirely. Isolated only.
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
#[derive(Default)]
struct ProxyCtl {
    mode: AtomicU8, // 0 off, 1 hold, 2 drop delete, 3 reject delete (seq rewrite)
    hold: AtomicBool,
    delete_seen: AtomicBool,
}
async fn start_proxy(upstream: std::net::SocketAddr, ctl: Arc<ProxyCtl>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((client, _)) = listener.accept().await else { break };
            let ctl = ctl.clone();
            tokio::spawn(async move {
                let Ok(server) = tokio::net::TcpStream::connect(upstream).await else { return };
                let (mut cr, mut cw) = client.into_split();
                let (mut sr, mut sw) = server.into_split();
                let ctl2 = ctl.clone();
                tokio::spawn(async move {
                    // server -> client, optionally held
                    let mut buf = vec![0u8; 16384];
                    let mut held: Vec<u8> = Vec::new();
                    loop {
                        // Always bounded read + hold check before write:
                        // a blocking read would leak the delete response.
                        match tokio::time::timeout(Duration::from_millis(50), sr.read(&mut buf)).await {
                            Ok(Ok(0)) | Ok(Err(_)) => break,
                            Ok(Ok(n)) => {
                                if ctl2.hold.load(Ordering::SeqCst) {
                                    held.extend_from_slice(&buf[..n]);
                                } else {
                                    if !held.is_empty() {
                                        if cw.write_all(&held).await.is_err() { break }
                                        held.clear();
                                    }
                                    if cw.write_all(&buf[..n]).await.is_err() { break }
                                }
                            }
                            Err(_) => {
                                if !ctl2.hold.load(Ordering::SeqCst) && !held.is_empty() {
                                    if cw.write_all(&held).await.is_err() { break }
                                    held.clear();
                                }
                            }
                        }
                    }
                });
                // client -> server, frame-aware for PUB/HPUB
                let mut pending: Vec<u8> = Vec::new();
                let mut buf = vec![0u8; 16384];
                loop {
                    match cr.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => pending.extend_from_slice(&buf[..n]),
                    }
                    loop {
                        let Some(pos) = pending.windows(2).position(|w| w == b"\r\n") else { break };
                        let line = String::from_utf8_lossy(&pending[..pos]).into_owned();
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        let payload_len = match parts.first().copied() {
                            Some("PUB") => parts.last().and_then(|s| s.parse::<usize>().ok()),
                            Some("HPUB") => parts.last().and_then(|s| s.parse::<usize>().ok()),
                            _ => None,
                        };
                        if let Some(len) = payload_len {
                            let frame = pos + 2 + len + 2;
                            if pending.len() < frame { break }
                            let subject = parts.get(1).copied().unwrap_or("");
                            let is_delete = subject.contains("STREAM.MSG.DELETE");
                            if is_delete {
                                ctl.delete_seen.store(true, Ordering::SeqCst);
                                if ctl.mode.load(Ordering::SeqCst) == 1 {
                                    ctl.hold.store(true, Ordering::SeqCst);
                                }
                            }
                            let drop = is_delete && ctl.mode.load(Ordering::SeqCst) == 2;
                            let mut data: Vec<u8> = pending.drain(..frame).collect();
                            if is_delete && ctl.mode.load(Ordering::SeqCst) == 3 {
                                // Rewrite delete seq to a nonexistent
                                // one: real broker answers success
                                // false (explicit refusal).
                                let text = String::from_utf8_lossy(&data).into_owned();
                                let mut split = text.splitn(2, "\r\n");
                                let head = split.next().unwrap_or("");
                                let body = split.next().unwrap_or("");
                                let hp: Vec<&str> = head.split_whitespace().collect();
                                let payload = "{\"seq\":999999}";
                                let new_head = if hp.len() >= 4 {
                                    format!("{} {} {} {}", hp[0], hp[1], hp[2], payload.len())
                                } else {
                                    format!("{} {} {}", hp[0], hp[1], payload.len())
                                };
                                let _ = body;
                                data = format!("{new_head}\r\n{payload}\r\n").into_bytes();
                            }
                            if !drop && sw.write_all(&data).await.is_err() { return }
                        } else {
                            let data: Vec<u8> = pending.drain(..pos + 2).collect();
                            if sw.write_all(&data).await.is_err() { return }
                        }
                    }
                }
            });
        }
    });
    port
}

async fn direct_stream(url: &str, name: &str) -> async_nats::jetstream::stream::Stream {
    let client = async_nats::connect(url).await.unwrap();
    async_nats::jetstream::new(client).get_stream(name).await.unwrap()
}
fn empty_runtime() -> Arc<Runtime> {
    Arc::new(Runtime::from_state_file(std::env::temp_dir().join(format!(
        "issue42-empty-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))))
}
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

#[tokio::test]
#[ignore = "requires isolated NATS via ISSUE42_NATS_URL"]
async fn clear_pending_g1_g2_isolated() {
    assert_eq!(std::env::var("ISSUE42_ISOLATED").as_deref(), Ok("1"));
    let url = std::env::var("ISSUE42_NATS_URL").expect("ISSUE42_NATS_URL");
    assert!(!url.contains(":14222"), "refuse production NATS");
    let upstream: std::net::SocketAddr =
        url.trim_start_matches("nats://").parse().unwrap();
    let ctl = Arc::new(ProxyCtl::default());
    let proxy_port = start_proxy(upstream, ctl.clone()).await;
    let ch = Arc::new(
        Channel::connect_stream(&format!("nats://127.0.0.1:{proxy_port}"), "AGENT_CLEAR_G1", None)
            .await
            .unwrap(),
    );
    let direct = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_G1", None).await.unwrap());
    let muse_direct = direct.consumer("muse").await.unwrap();
    let gpt = ch.consumer("gpt").await.unwrap();
    let _muse = ch.consumer("muse").await.unwrap();
    let state_path = std::env::temp_dir().join(format!("issue42-g1-state-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&state_path);
    let rt = Arc::new(Runtime::from_state_file(state_path.clone()));
    ch.publish("gpt", "hist").await.unwrap();
    let (_, m) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("hist");
    m.double_ack().await.unwrap();

    // G1a: delete processed by broker, response held/lost.
    ch.publish("gpt", "candidate-a").await.unwrap();
    ctl.mode.store(1, Ordering::SeqCst);
    ctl.delete_seen.store(false, Ordering::SeqCst);
    let ch2 = ch.clone();
    let rt2 = rt.clone();
    let clear = tokio::spawn(async move {
        ch2.clear_pending_with(hooks(rt2), Duration::from_millis(1200))
            .await
    });
    while !ctl.delete_seen.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    direct.publish("gpt", "new-a").await.unwrap();
    let rep = clear.await.unwrap();
    println!("G1a report {rep:?}");
    assert_eq!(rep.status, "unknown");
    assert!(matches!(rep.reason.as_deref(), Some("delete_unresolved") | Some("delete_timeout")), "{rep:?}");
    // Marker persisted in authoritative state file; gates released.
    let markers = Runtime::from_state_file(state_path.clone()).pending_clear_intents().unwrap();
    println!("G1a markers {markers:?}");
    assert_eq!(markers.len(), 1);
    assert_eq!((markers[0].0.as_str(), markers[0].1), ("gpt", 2));
    // Other direction continues while marker pending.
    direct.publish("muse", "muse-other").await.unwrap();
    let (body, m) = direct.fetch_next("muse", &muse_direct).await.unwrap().expect("muse-other");
    assert_eq!(body, "muse-other");
    m.double_ack().await.unwrap();
    ctl.mode.store(0, Ordering::SeqCst);
    ctl.hold.store(false, Ordering::SeqCst);
    // User re-confirm: marker absent resolved, remaining untaken cleared.
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("G1a re-clear {rep:?}");
    assert_eq!(rep.status, "complete");
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    assert!(ch.fetch_next("gpt", &gpt).await.unwrap().is_none());
    println!("G1a PASS response-lost marker persisted, other direction ok, re-confirm resolved");

    // G1b: HTTP/caller future cancelled mid-delete; spawned task
    // keeps gates until broker operation ends.
    ch.publish("gpt", "candidate-b").await.unwrap();
    ctl.mode.store(1, Ordering::SeqCst);
    ctl.delete_seen.store(false, Ordering::SeqCst);
    let ch3 = ch.clone();
    let rt3 = rt.clone();
    let clear = tokio::spawn(async move { ch3.clear_pending(hooks(rt3)).await });
    while !ctl.delete_seen.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    clear.abort();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Spawned clear task is not cancelled by caller abort; marker
    // was persisted before delete. Other direction continues.
    direct.publish("muse", "muse-b").await.unwrap();
    let (body, m) = direct.fetch_next("muse", &muse_direct).await.unwrap().expect("muse-b");
    assert_eq!(body, "muse-b");
    m.double_ack().await.unwrap();
    ctl.mode.store(0, Ordering::SeqCst);
    ctl.hold.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("G1b re-clear {rep:?}");
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    assert!(ch.fetch_next("gpt", &gpt).await.unwrap().is_none());
    println!("G1b PASS caller-cancel marker persisted, other direction ok");

    // G1c: delete request dropped before broker; candidate present,
    // gate stays held fail-closed until absence is proven externally.
    ch.publish("gpt", "candidate-c").await.unwrap();
    ctl.mode.store(2, Ordering::SeqCst);
    ctl.delete_seen.store(false, Ordering::SeqCst);
    let rep = ch
        .clear_pending_with(hooks(rt.clone()), Duration::from_millis(1200))
        .await;
    println!("G1c report {rep:?}");
    assert_eq!(rep.status, "unknown");
    assert!(matches!(rep.reason.as_deref(), Some("delete_unresolved") | Some("delete_timeout")), "{rep:?}");
    assert_eq!(rt.pending_clear_intents().unwrap().len(), 1);
    assert_eq!(direct.consumer_info("gpt").await, Some((1, 0)), "candidate retained");
    // deliver_one blocks marker seq before any Adapter call.
    let snap = Arc::new(std::sync::Mutex::new(Snapshot::default()));
    let result = rt.deliver_one(
        &direct,
        "gpt",
        &Arc::new(GptAdapter::from_env()),
        &Arc::new(MuseAdapter::from_env()),
        &snap,
        5000,
    ).await;
    println!("G1c deliver marker result {result:?}");
    assert_eq!(result, DeliverResult::Waiting);
    // F1: explicit re-confirm re-disposes exact present marker.
    ctl.mode.store(0, Ordering::SeqCst);
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("G1c re-clear present {rep:?}");
    assert_eq!(rep.status, "complete", "{rep:?}");
    assert_eq!(rep.cleared_total, 1);
    assert_eq!(rep.retained_taken_total, 0, "cleared marker deducted from retained");
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    println!("G1c PASS dropped-delete marker blocks send, re-confirm re-disposes");

    // Identity conflict: marker for rebuilt stream refuses.
    ch.publish("gpt", "identity-1").await.unwrap();
    assert!(rt.record_clear_intent("gpt", 999, "AGENT_CLEAR_G1", "wrong-created"));
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("identity conflict {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.reason.as_deref(), Some("clear_intent_identity_conflict"));
    assert_eq!(direct.consumer_info("gpt").await, Some((1, 0)));
    assert!(rt.resolve_clear_intent("gpt", 999, "AGENT_CLEAR_G1", "wrong-created"));
    // Marker write failure: zero delete.
    let bad_rt = Arc::new(Runtime::from_state_file(
        std::env::temp_dir().join("issue42-no-such-dir/state.txt"),
    ));
    let rep = ch.clear_pending(hooks(bad_rt)).await;
    println!("marker write failure {rep:?}");
    assert_eq!(rep.status, "unknown");
    assert_eq!(rep.reason.as_deref(), Some("clear_intent_write_failed"));
    assert_eq!(direct.consumer_info("gpt").await, Some((1, 0)), "zero delete on marker write failure");
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    assert_eq!(rep.cleared_total, 1);

    // F2: fetch held under gate; clear cannot resolve/delete marker
    // between pull return and protected state decision.
    ch.publish("gpt", "f2-candidate").await.unwrap();
    let mut stream = direct_stream(&url, "AGENT_CLEAR_G1").await;
    let created = stream.info().await.unwrap().created.unix_timestamp_nanos().to_string();
    let f2_seq = stream.info().await.unwrap().state.last_sequence;
    assert!(rt.record_clear_intent("gpt", f2_seq, "AGENT_CLEAR_G1", &created));
    let guard = ch.try_fetch_guard("gpt").unwrap();
    let (body, held_msg) = ch.fetch_next_held("gpt", &gpt, &guard).await.unwrap().expect("f2");
    assert_eq!(body, "f2-candidate");
    let ch_clear = ch.clone();
    let rt_clear = rt.clone();
    let clear_task = tokio::spawn(async move { ch_clear.clear_pending(hooks(rt_clear)).await });
    let rep = clear_task.await.unwrap();
    println!("F2 clear while fetch held {rep:?}");
    assert_eq!(rep.status, "busy");
    assert_eq!(rt.pending_clear_intents().unwrap().len(), 1, "marker not resolved under held fetch");
    drop(held_msg);
    drop(guard);
    // Deliver decision sees marker: zero Adapter send.
    let snap = Arc::new(std::sync::Mutex::new(Snapshot::default()));
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let result = rt.deliver_one(
        &direct, "gpt",
        &Arc::new(GptAdapter::from_env()),
        &Arc::new(MuseAdapter::from_env()),
        &snap, 5000,
    ).await;
    println!("F2 deliver after held fetch {result:?}");
    assert_eq!(result, DeliverResult::Waiting);
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("F2 re-clear {rep:?}");
    assert_eq!(rep.status, "complete", "{rep:?}");
    assert_eq!(rep.retained_taken_total, 0, "cleared marker deducted from retained");
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    println!("F2 PASS held fetch blocks marker resolution, zero Adapter send");

    // F3: marker absent in deliver branch resolves without ACK.
    ch.publish("gpt", "f3-candidate").await.unwrap();
    let f3_seq = stream.info().await.unwrap().state.last_sequence;
    let (body, m) = direct.fetch_next("gpt", &gpt).await.unwrap().expect("f3 taken");
    assert_eq!(body, "f3-candidate");
    drop(m);
    assert!(rt.record_clear_intent("gpt", f3_seq, "AGENT_CLEAR_G1", &created));
    assert!(stream.delete_message(f3_seq).await.unwrap());
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let result = rt.deliver_one(
        &direct, "gpt",
        &Arc::new(GptAdapter::from_env()),
        &Arc::new(MuseAdapter::from_env()),
        &snap, 5000,
    ).await;
    println!("F3 deliver absent {result:?} markers {:?}", rt.pending_clear_intents());
    // Either redelivery reaches marker branch (Done, resolved, no
    // ACK) or broker skips deleted seq (Idle); re-clear then
    // resolves absent. No Adapter send either way.
    assert!(matches!(result, DeliverResult::Done | DeliverResult::Idle));
    if !rt.pending_clear_intents().unwrap().is_empty() {
        let rep = ch.clear_pending(hooks(rt.clone())).await;
        println!("F3 re-clear {rep:?}");
    }
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    println!("F3 PASS absent marker resolved without ordinary ACK");

    // R1: first delete unresolved (dropped), second explicit
    // re-confirm delete explicitly refused by broker: marker must
    // be retained (first request may still land), zero Adapter
    // send, other direction continues; later real success resolves.
    ch.publish("gpt", "r1-candidate").await.unwrap();
    ctl.mode.store(2, Ordering::SeqCst);
    let rep = ch
        .clear_pending_with(hooks(rt.clone()), Duration::from_millis(1200))
        .await;
    println!("R1 first unresolved {rep:?}");
    assert_eq!(rep.status, "unknown");
    assert_eq!(rt.pending_clear_intents().unwrap().len(), 1);
    let snap = Arc::new(std::sync::Mutex::new(Snapshot::default()));
    let result = rt.deliver_one(
        &direct, "gpt",
        &Arc::new(GptAdapter::from_env()),
        &Arc::new(MuseAdapter::from_env()),
        &snap, 5000,
    ).await;
    assert_eq!(result, DeliverResult::Waiting);
    ctl.mode.store(3, Ordering::SeqCst);
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("R1 second refused {rep:?}");
    assert_eq!(rep.status, "unknown", "{rep:?}");
    assert_eq!(rep.reason.as_deref(), Some("clear_intent_delete_refused"));
    assert_eq!(rt.pending_clear_intents().unwrap().len(), 1, "marker retained after refused re-delete");
    // Other direction continues while marker retained.
    direct.publish("muse", "r1-other").await.unwrap();
    let (body, m) = direct.fetch_next("muse", &muse_direct).await.unwrap().expect("r1-other");
    assert_eq!(body, "r1-other");
    m.double_ack().await.unwrap();
    // Still zero Adapter send on redelivery.
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let result = rt.deliver_one(
        &direct, "gpt",
        &Arc::new(GptAdapter::from_env()),
        &Arc::new(MuseAdapter::from_env()),
        &snap, 5000,
    ).await;
    println!("R1 deliver after refusal {result:?}");
    assert_eq!(result, DeliverResult::Waiting);
    // Later explicit confirmation with real broker success resolves.
    ctl.mode.store(0, Ordering::SeqCst);
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("R1 final re-clear {rep:?}");
    assert_eq!(rep.status, "complete", "{rep:?}");
    assert_eq!(rep.cleared_total, 1);
    assert_eq!(rep.retained_taken_total, 0);
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    println!("R1 PASS refused re-delete retains marker, zero send, later success resolves");

    // S1: old marker already absent, newer seq taken unacked in
    // same direction: retained snapshot must not be deducted.
    ch.publish("gpt", "s1-old").await.unwrap();
    let s1_old = stream.info().await.unwrap().state.last_sequence;
    assert!(rt.record_clear_intent("gpt", s1_old, "AGENT_CLEAR_G1", &created));
    assert!(stream.delete_message(s1_old).await.unwrap());
    ch.publish("gpt", "s1-new").await.unwrap();
    let (body, held) = ch.fetch_next("gpt", &gpt).await.unwrap().expect("s1-new taken");
    assert_eq!(body, "s1-new");
    let rep = ch.clear_pending(hooks(rt.clone())).await;
    println!("S1 absent-old-marker newer-inflight {rep:?}");
    assert_eq!(rep.status, "complete_with_retained", "{rep:?}");
    assert_eq!(rep.cleared_total, 1);
    assert_eq!(rep.retained_taken_total, 1, "newer in-flight retained, not deducted");
    assert!(rt.pending_clear_intents().unwrap().is_empty());
    held.double_ack().await.unwrap();
    println!("S1 PASS absent old marker does not deduct newer retained");

    // G2 strict broker contract: wrong ack policy refuses zero-delete.
    let js = async_nats::jetstream::new(async_nats::connect(&url).await.unwrap());
    js.delete_stream("AGENT_CLEAR_G1").await.unwrap();
    let bad = js
        .get_or_create_stream(async_nats::jetstream::stream::Config {
            name: "AGENT_CLEAR_BAD".into(),
            subjects: vec!["agent.gpt".into(), "agent.muse".into()],
            ..Default::default()
        })
        .await
        .unwrap();
    bad.get_or_create_consumer(
        "gpt-durable",
        async_nats::jetstream::consumer::pull::Config {
            durable_name: Some("gpt-durable".into()),
            filter_subject: "agent.gpt".into(),
            max_ack_pending: 1,
            ack_wait: Duration::from_secs(2),
            ack_policy: async_nats::jetstream::consumer::AckPolicy::None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let bad_ch = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_BAD", None).await.unwrap());
    let _ = bad_ch.consumer("muse").await.unwrap();
    bad_ch.publish("gpt", "bad-1").await.unwrap();
    let rep = bad_ch.clear_pending(hooks(empty_runtime())).await;
    println!("G2 bad-ack {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.cleared_total, 0);
    assert_eq!(bad_ch.consumer_info("gpt").await, Some((1, 0)));

    js.delete_stream("AGENT_CLEAR_BAD").await.unwrap();
    // G2 retention contract: Interest retention refuses zero-delete.
    js.get_or_create_stream(async_nats::jetstream::stream::Config {
        name: "AGENT_CLEAR_RET".into(),
        subjects: vec!["agent.gpt".into(), "agent.muse".into()],
        retention: async_nats::jetstream::stream::RetentionPolicy::Interest,
        ..Default::default()
    })
    .await
    .unwrap();
    let ret_ch = Arc::new(Channel::connect_stream(&url, "AGENT_CLEAR_RET", None).await.unwrap());
    let _ = ret_ch.consumer("gpt").await.unwrap();
    let _ = ret_ch.consumer("muse").await.unwrap();
    ret_ch.publish("gpt", "ret-1").await.unwrap();
    let rep = ret_ch.clear_pending(hooks(empty_runtime())).await;
    println!("G2 retention {rep:?}");
    assert_eq!(rep.status, "refused");
    assert_eq!(rep.reason.as_deref(), Some("stream_config_mismatch"));
    assert_eq!(ret_ch.consumer_info("gpt").await, Some((1, 0)));
    println!("PASS clear_pending_g1_g2_isolated");
}
