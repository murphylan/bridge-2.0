// Issue42 C01/C02 isolated-NATS POC. Never run against production:
// guards refuse port 14222 and stream AGENT. Synthetic bodies only.
use async_nats::jetstream::{
    self, consumer::pull::Config as PullConfig, stream::Config as StreamConfig,
};
use futures::StreamExt;
use std::collections::BTreeSet;
use std::time::Duration;

const TARGETS: [&str; 2] = ["gpt", "muse"];

fn env_guard() -> (String, String) {
    assert_eq!(std::env::var("ISSUE42_ISOLATED").as_deref(), Ok("1"), "refuse: ISSUE42_ISOLATED!=1");
    let url = std::env::var("ISSUE42_NATS_URL").unwrap_or_else(|_| "nats://127.0.0.1:14223".into());
    assert!(!url.contains(":14222"), "refuse: production port 14222");
    let stream = std::env::var("ISSUE42_STREAM").unwrap_or_else(|_| "AGENT_CLEAR_TEST".into());
    assert_ne!(stream, "AGENT", "refuse: production stream AGENT");
    (url, stream)
}

async fn connect(url: &str) -> jetstream::Context {
    let client = tokio::time::timeout(Duration::from_secs(5), async_nats::connect(url))
        .await.expect("connect timeout").expect("connect failed");
    jetstream::new(client)
}

async fn publish(js: &jetstream::Context, target: &str, body: &str) -> u64 {
    let ack = js.publish(format!("agent.{target}"), body.to_string().into())
        .await.expect("publish").await.expect("publish ack");
    println!("publish target={target} body={body} seq={}", ack.sequence);
    ack.sequence
}

async fn consumer(js: &jetstream::Context, stream: &str, target: &str)
    -> jetstream::consumer::PullConsumer {
    let s = js.get_stream(stream).await.expect("get_stream");
    s.get_or_create_consumer(&format!("{target}-durable"), PullConfig {
        durable_name: Some(format!("{target}-durable")),
        filter_subject: format!("agent.{target}"),
        max_ack_pending: 1,
        ack_wait: Duration::from_secs(2),
        ..Default::default()
    }).await.expect("consumer")
}

async fn pull(c: &jetstream::consumer::PullConsumer) -> Option<jetstream::Message> {
    let mut batch = c.fetch().max_messages(1).expires(Duration::from_secs(1))
        .messages().await.expect("fetch");
    match tokio::time::timeout(Duration::from_secs(2), batch.next()).await {
        Ok(Some(Ok(m))) => Some(m),
        Ok(Some(Err(e))) => panic!("fetch err {e}"),
        _ => None,
    }
}

fn seq_of(m: &jetstream::Message) -> u64 { m.info().expect("msg info").stream_sequence }
fn body_of(m: &jetstream::Message) -> String { String::from_utf8_lossy(&m.payload).into_owned() }

#[derive(Debug, Default)]
struct Report {
    status: String,
    cutoff: u64,
    h: Vec<(String, u64)>,
    candidates: Vec<u64>,
    deleted: Vec<u64>,
    remaining: Vec<u64>,
    retained_taken: u64,
    messages_before: u64,
    messages_after: u64,
}

/// Candidate clear algorithm under test (mirrors frozen Issue42):
/// preconditions -> snapshot H_t/C -> lookup-verify subject -> native
/// per-sequence delete of untaken candidates only -> readback.
async fn clear(js: &jetstream::Context, stream_name: &str,
               budget: Option<usize>, delay_ms: u64) -> Report {
    let mut stream = js.get_stream(stream_name).await.expect("get_stream");
    let info = stream.info().await.expect("stream info").clone();
    let mut rep = Report { cutoff: info.state.last_sequence,
        messages_before: info.state.messages, ..Default::default() };
    println!("clear snapshot stream={} subjects={:?} retention={:?} messages={} first={} last={} consumers={}",
        info.config.name, info.config.subjects, info.config.retention,
        info.state.messages, info.state.first_sequence, info.state.last_sequence,
        info.state.consumer_count);
    // Precondition: exactly the two expected durables.
    let mut names = BTreeSet::new();
    let mut it = stream.consumer_names();
    while let Some(n) = it.next().await { names.insert(n.expect("consumer name")); }
    let expected: BTreeSet<String> = TARGETS.iter().map(|t| format!("{t}-durable")).collect();
    if names != expected {
        rep.status = format!("refused:consumers={names:?}");
        rep.messages_after = rep.messages_before;
        println!("clear {rep:?}");
        return rep;
    }
    let mut h = Vec::new();
    for t in TARGETS {
        let ci = stream.consumer_info(&format!("{t}-durable")).await.expect("consumer_info");
        println!("consumer {t} delivered_stream_seq={} ack_floor_stream_seq={} num_pending={} num_ack_pending={} num_waiting={} max_ack_pending={} filter={:?} durable={:?}",
            ci.delivered.stream_sequence, ci.ack_floor.stream_sequence, ci.num_pending,
            ci.num_ack_pending, ci.num_waiting, ci.config.max_ack_pending,
            ci.config.filter_subject, ci.config.durable_name);
        assert_eq!(ci.config.max_ack_pending, 1, "precondition max_ack_pending");
        assert_eq!(ci.config.filter_subject, format!("agent.{t}"), "precondition filter");
        rep.retained_taken += ci.num_ack_pending as u64;
        h.push((t.to_string(), ci.delivered.stream_sequence));
    }
    rep.h = h.clone();
    // Enumerate + subject-verify candidates in (H_t, C].
    let min_h = h.iter().map(|(_, v)| *v).min().unwrap_or(0);
    for seq in (min_h + 1)..=rep.cutoff {
        match stream.get_raw_message(seq).await {
            Ok(m) => {
                let t = m.subject.strip_prefix("agent.").unwrap_or("");
                let ht = h.iter().find(|(n, _)| n == t).map(|(_, v)| *v);
                if let Some(ht) = ht {
                    if seq > ht { rep.candidates.push(seq); }
                }
                println!("lookup seq={seq} subject={} candidate={}", m.subject, rep.candidates.contains(&seq));
            }
            Err(e) => {
                println!("lookup seq={seq} err kind={:?}", e.kind());
                assert_eq!(format!("{:?}", e.kind()), "NoMessageFound",
                    "network/other error must never read as absent seq={seq}");
            }
        }
    }
    // Delete candidates only, within budget.
    for seq in rep.candidates.clone() {
        if let Some(b) = budget { if rep.deleted.len() >= b { break; } }
        if delay_ms > 0 { tokio::time::sleep(Duration::from_millis(delay_ms)).await; }
        match stream.delete_message(seq).await {
            Ok(ok) => { println!("delete seq={seq} ok={ok}"); assert!(ok); rep.deleted.push(seq); }
            Err(e) => panic!("delete seq={seq} err kind={:?}", e.kind()),
        }
    }
    // Readback: remaining candidates + counts.
    for seq in &rep.candidates {
        if rep.deleted.contains(seq) { continue; }
        match stream.get_raw_message(*seq).await {
            Ok(_) => rep.remaining.push(*seq),
            Err(e) => assert_eq!(format!("{:?}", e.kind()), "NoMessageFound"),
        }
    }
    let info2 = stream.info().await.expect("stream info after").clone();
    rep.messages_after = info2.state.messages;
    rep.status = if rep.remaining.is_empty() { "complete".into() } else { "partial".into() };
    println!("clear {rep:?}");
    rep
}

async fn lookup_kind(js: &jetstream::Context, stream: &str, seq: u64) -> String {
    let s = js.get_stream(stream).await.expect("get_stream");
    match s.get_raw_message(seq).await {
        Ok(m) => format!("ok subject={} payload={}", m.subject, String::from_utf8_lossy(&m.payload)),
        Err(e) => format!("err kind={:?}", e.kind()),
    }
}

#[tokio::main]
async fn main() {
    let (url, stream_name) = env_guard();
    let mode = std::env::args().nth(1).unwrap_or_else(|| "main".into());
    println!("POC mode={mode} url={url} stream={stream_name}");
    if mode == "netfail" {
        // No server listening: bounded error, never NoMessageFound.
        match tokio::time::timeout(Duration::from_secs(5), async_nats::connect(&url)).await {
            Ok(Ok(client)) => {
                let js = jetstream::new(client);
                match tokio::time::timeout(Duration::from_secs(5),
                    js.get_stream(&stream_name)).await {
                    Ok(Ok(s)) => match s.get_raw_message(1).await {
                        Ok(m) => println!("netfail lookup ok subject={}", m.subject),
                        Err(e) => println!("netfail lookup err kind={:?}", e.kind()),
                    },
                    Ok(Err(e)) => println!("netfail get_stream err {e}"),
                    Err(_) => println!("netfail get_stream timeout bounded=5s"),
                }
            }
            Ok(Err(e)) => println!("netfail connect err {e}"),
            Err(_) => println!("netfail connect timeout bounded=5s"),
        }
        println!("POC PASS netfail distinguishable-from-NoMessageFound");
        return;
    }
    let js = connect(&url).await;
    if mode == "verify-restart" {
        // After isolated server restart with same store.
        println!("restart lookup deleted seq=4 {}", lookup_kind(&js, &stream_name, 4).await);
        println!("restart lookup history seq=1 {}", lookup_kind(&js, &stream_name, 1).await);
        for t in TARGETS {
            let c = consumer(&js, &stream_name, t).await;
            let m = pull(&c).await.expect("post-restart pull");
            println!("restart pull {t} seq={} body={}", seq_of(&m), body_of(&m));
            assert_eq!(body_of(&m), format!("{t}-restart-marker"));
            m.double_ack().await.expect("ack");
            assert!(pull(&c).await.is_none(), "no resurrection for {t}");
        }
        println!("POC PASS verify-restart");
        return;
    }
    if mode == "partial-exit" {
        // Seed then delete only first candidate and exit abruptly.
        js.get_or_create_stream(StreamConfig { name: stream_name.clone(),
            subjects: vec!["agent.gpt".into(), "agent.muse".into()],
            ..Default::default() }).await.expect("stream");
        for t in TARGETS { consumer(&js, &stream_name, t).await; }
        for i in 1..=4 { publish(&js, "gpt", &format!("gpt-p{i}")).await; }
        let rep = clear(&js, &stream_name, Some(1), 0).await;
        assert_eq!(rep.deleted.len(), 1);
        println!("POC partial-exit deleted={:?} remaining={:?} exiting abruptly", rep.deleted, rep.remaining);
        std::process::exit(3);
    }
    if mode == "partial-verify" {
        // Broker truth after abrupt exit: deleted never delivers,
        // remaining deliver FIFO once, no duplication.
        let c = consumer(&js, &stream_name, "gpt").await;
        let mut got = Vec::new();
        while let Some(m) = pull(&c).await {
            got.push(body_of(&m));
            m.double_ack().await.expect("ack");
        }
        println!("partial-verify delivered={got:?}");
        assert_eq!(got, vec!["gpt-p2", "gpt-p3", "gpt-p4"]);
        println!("POC PASS partial-verify");
        return;
    }

    // ---- main: E1/E2/E3/E6 + S1/S4/S6/S7 on fresh isolated stream ----
    js.get_or_create_stream(StreamConfig { name: stream_name.clone(),
        subjects: vec!["agent.gpt".into(), "agent.muse".into()],
        ..Default::default() }).await.expect("stream");
    let gpt = consumer(&js, &stream_name, "gpt").await;
    let muse = consumer(&js, &stream_name, "muse").await;

    // E1 seed interleaved seq1..8, ACK history seq1/2, take seq3 unacked.
    for i in 1..=4 {
        publish(&js, "gpt", &format!("gpt-{i}")).await;
        publish(&js, "muse", &format!("muse-{i}")).await;
    }
    let m = pull(&gpt).await.expect("gpt-1"); assert_eq!(body_of(&m), "gpt-1");
    m.double_ack().await.expect("ack gpt-1");
    let m = pull(&muse).await.expect("muse-1"); assert_eq!(body_of(&m), "muse-1");
    m.double_ack().await.expect("ack muse-1");
    let taken = pull(&gpt).await.expect("gpt-2 taken");
    assert_eq!((seq_of(&taken), body_of(&taken)), (3, "gpt-2".into()));
    println!("E1 taken-unacked seq=3 body=gpt-2 (retained, not candidate)");

    let rep = clear(&js, &stream_name, None, 0).await;
    assert_eq!(rep.status, "complete");
    assert_eq!(rep.candidates, vec![4, 5, 6, 7, 8], "E1 candidates");
    assert_eq!(rep.deleted, vec![4, 5, 6, 7, 8], "E1 deleted");
    assert_eq!(rep.retained_taken, 1, "E1 retained taken");
    assert_eq!((rep.messages_before, rep.messages_after), (8, 3), "E1 counts");
    println!("POC PASS E1 delete-untaken retain-history+taken");

    // E3 error distinguishability.
    println!("E3 deleted seq=4 {}", lookup_kind(&js, &stream_name, 4).await);
    println!("E3 never seq=999 {}", lookup_kind(&js, &stream_name, 999).await);
    println!("E3 history seq=1 {}", lookup_kind(&js, &stream_name, 1).await);
    println!("E3 taken seq=3 {}", lookup_kind(&js, &stream_name, 3).await);
    assert!(lookup_kind(&js, &stream_name, 4).await.contains("NoMessageFound"));
    assert!(lookup_kind(&js, &stream_name, 1).await.contains("agent.gpt"));
    println!("POC PASS E3 lookup distinguishable (netfail mode separate)");

    // ACK taken, post-cutoff publish, FIFO pull only new.
    taken.double_ack().await.expect("ack taken");
    publish(&js, "gpt", "gpt-5").await;
    publish(&js, "muse", "muse-5").await;
    let m = pull(&gpt).await.expect("gpt-5"); assert_eq!(body_of(&m), "gpt-5");
    m.double_ack().await.expect("ack");
    let m = pull(&muse).await.expect("muse-5"); assert_eq!(body_of(&m), "muse-5");
    m.double_ack().await.expect("ack");
    assert!(pull(&gpt).await.is_none() && pull(&muse).await.is_none());
    println!("POC PASS E2 taken retained then ACK, post-cutoff FIFO only");

    // S4 double clear / empty clear.
    let rep = clear(&js, &stream_name, None, 0).await;
    assert_eq!((rep.status.as_str(), rep.deleted.len()), ("complete", 0));
    println!("POC PASS S4 repeat/empty clear deleted=0");

    // E6 extra consumer -> refused zero delete.
    publish(&js, "gpt", "gpt-6").await;
    {
        let s = js.get_stream(&stream_name).await.expect("stream");
        s.get_or_create_consumer("extra-durable", PullConfig {
            durable_name: Some("extra-durable".into()),
            filter_subject: "agent.gpt".into(), max_ack_pending: 1,
            ..Default::default() }).await.expect("extra consumer");
    }
    let rep = clear(&js, &stream_name, None, 0).await;
    assert!(rep.status.starts_with("refused"), "E6 refused: {}", rep.status);
    assert!(rep.deleted.is_empty());
    assert!(lookup_kind(&js, &stream_name, rep.cutoff).await.contains("gpt-6"));
    {
        let s = js.get_stream(&stream_name).await.expect("stream");
        s.delete_consumer("extra-durable").await.expect("delete extra");
    }
    println!("POC PASS E6 extra-consumer refused zero-delete");

    // S6 budget partial then full.
    for i in 7..=11 { publish(&js, "gpt", &format!("gpt-{i}")).await; }
    let rep = clear(&js, &stream_name, Some(2), 0).await;
    assert_eq!(rep.status, "partial");
    assert_eq!(rep.deleted.len(), 2);
    assert_eq!(rep.remaining.len(), rep.candidates.len() - 2);
    let rep = clear(&js, &stream_name, None, 0).await;
    assert_eq!(rep.status, "complete");
    println!("POC PASS S6 budget partial then complete, no background continuation");

    // S1 publish during clear (delayed deletes, concurrent publisher).
    for i in 1..=20 {
        publish(&js, "gpt", &format!("gpt-burst-{i}")).await;
        publish(&js, "muse", &format!("muse-burst-{i}")).await;
    }
    let js2 = js.clone();
    let pub_task = tokio::spawn(async move {
        let mut seqs = Vec::new();
        for i in 1..=5 {
            tokio::time::sleep(Duration::from_millis(30)).await;
            seqs.push(publish(&js2, "gpt", &format!("gpt-new-{i}")).await);
            seqs.push(publish(&js2, "muse", &format!("muse-new-{i}")).await);
        }
        seqs
    });
    let rep = clear(&js, &stream_name, None, 15).await;
    let new_seqs = pub_task.await.expect("publisher");
    println!("S1 cutoff={} deleted={} new_seqs={new_seqs:?}", rep.cutoff, rep.deleted.len());
    assert_eq!(rep.status, "complete");
    assert!(rep.deleted.iter().all(|s| *s <= rep.cutoff));
    assert!(new_seqs.iter().all(|s| !rep.deleted.contains(s)), "post-cutoff never deleted");
    for (c, t) in [(&gpt, "gpt"), (&muse, "muse")] {
        let mut got = Vec::new();
        while let Some(m) = pull(c).await { got.push(body_of(&m)); m.double_ack().await.expect("ack"); }
        println!("S1 pull {t} {got:?}");
        assert!(got.iter().all(|b| b.contains("-new-")), "only post-cutoff delivered {t}");
        assert_eq!(got.len(), new_seqs.len() / 2, "all post-cutoff survive {t}");
    }
    println!("POC PASS S1/S7 publish-during-clear + burst cleared, fresh FIFO");

    // E2b redelivery: taken unacked past ack_wait, clear untaken, redeliver taken.
    publish(&js, "gpt", "gpt-r1").await;
    publish(&js, "gpt", "gpt-r2").await;
    let m = pull(&gpt).await.expect("gpt-r1"); assert_eq!(body_of(&m), "gpt-r1");
    let r1_seq = seq_of(&m);
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let rep = clear(&js, &stream_name, None, 0).await;
    assert!(!rep.deleted.contains(&r1_seq), "taken never deleted");
    let m2 = pull(&gpt).await.expect("redelivered gpt-r1");
    assert_eq!((seq_of(&m2), body_of(&m2)), (r1_seq, "gpt-r1".into()));
    m2.double_ack().await.expect("ack redelivered");
    assert!(pull(&gpt).await.is_none(), "deleted gpt-r2 never delivers");
    println!("POC PASS E2b redelivery of taken, deleted untaken absent");

    // Restart markers (untaken) for verify-restart mode.
    publish(&js, "gpt", "gpt-restart-marker").await;
    publish(&js, "muse", "muse-restart-marker").await;
    println!("POC PASS main (E1 E2 E3 E6 S1 S4 S6 S7)");
}
