// F03 isolated auth acceptance: requires auth-enabled isolated NATS.
// Env: A07_NATS_URL, A07_NATS_TOKEN (never commit real values).
// Round2: A07_UNAUTH_NATS_URL = isolated JetStream NATS WITHOUT auth.
use bridge_backend::channel::{next_body, Channel};

fn isolated(url: &str) {
    // Reject production ports (14222 NATS / 18765 API / 13200 Web).
    for p in [":14222", ":18765", ":13200"] {
        assert!(!url.contains(p), "isolated test must not use production port {p}");
    }
}

#[tokio::test]
#[ignore = "requires isolated auth NATS via A07_NATS_URL/A07_NATS_TOKEN"]
async fn a07_auth_rejects_and_accepts() {
    let url = std::env::var("A07_NATS_URL").expect("A07_NATS_URL");
    isolated(&url);
    let token = std::env::var("A07_NATS_TOKEN").expect("A07_NATS_TOKEN");
    assert!(Channel::connect_stream(&url, "AGENT_A07", None).await.is_err(), "no token must be rejected");
    assert!(Channel::connect_stream(&url, "AGENT_A07", Some("wrong-token-value-123")).await.is_err(), "wrong token must be rejected");
    assert!(Channel::connect(&url, "").await.is_err(), "empty token must be rejected");
    let ch = Channel::connect_stream(&url, "AGENT_A07", Some(&token)).await.expect("correct token");
    ch.publish("gpt", "a07-to-gpt").await.expect("publish gpt");
    ch.publish("muse", "a07-to-muse").await.expect("publish muse");
    for (target, want) in [("gpt", "a07-to-gpt"), ("muse", "a07-to-muse")] {
        let c = ch.consumer(target).await.expect("consumer");
        let (body, msg) = next_body(&c).await.expect("fetch").expect("message");
        assert_eq!(body, want);
        msg.double_ack().await.expect("ack");
    }
}

#[tokio::test]
#[ignore = "requires isolated unauth NATS via A07_UNAUTH_NATS_URL/A07_NATS_TOKEN"]
async fn a07_unauth_server_rejected() {
    // Valid local token + legacy unauthenticated server: Channel must
    // fail closed on server INFO auth_required=false, before stream
    // creation / PM start.
    let url = std::env::var("A07_UNAUTH_NATS_URL").expect("A07_UNAUTH_NATS_URL");
    isolated(&url);
    let token = std::env::var("A07_NATS_TOKEN").expect("A07_NATS_TOKEN");
    let r = Channel::connect_stream(&url, "AGENT_A07_UNAUTH", Some(&token)).await;
    assert!(r.is_err(), "unauthenticated server must be rejected");
    assert!(Channel::connect(&url, &token).await.is_err(), "production connect must reject unauth server");
}
