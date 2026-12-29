use bridge_backend::channel::{next_body, Channel};
#[tokio::main]
async fn main() {
    let url = std::env::args().nth(1).unwrap();
    let mode = std::env::args().nth(2).unwrap();
    let ch = Channel::connect_stream(&url, "AGENT", None).await.unwrap();
    if mode == "publish" {
        ch.publish("gpt", "m1").await.unwrap();
        ch.publish("gpt", "m2").await.unwrap();
        ch.publish("muse", "x1").await.unwrap();
        println!("published");
    } else {
        let c = ch.consumer("gpt").await.unwrap();
        let (b1, m1) = next_body(&c).await.unwrap().unwrap();
        println!("first={b1}");
        // no ack: redelivery check happens on next run with same durable
        if mode == "consume-ack" {
            m1.double_ack().await.unwrap();
            let (b2, m2) = next_body(&c).await.unwrap().unwrap();
            println!("second={b2}");
            m2.double_ack().await.unwrap();
        }
    }
}
