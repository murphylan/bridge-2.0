// F03 isolated auth acceptance: requires auth-enabled isolated NATS.
// Env: A07_NATS_URL, A07_NATS_TOKEN (never commit real values).
use bridge_backend::channel::{next_body, Channel};
#[tokio::test]
#[ignore = "requires isolated auth NATS via A07_NATS_URL/A07_NATS_TOKEN"]
async fn a07_auth_rejects_and_accepts() {
    let url = std::env::var("A07_NATS_URL").expect("A07_NATS_URL");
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
