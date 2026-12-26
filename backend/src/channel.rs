use async_nats::jetstream::{
    self, consumer::pull::Config as PullConfig, stream::Config as StreamConfig,
};
use futures::StreamExt;
/// Message Channel (0207): real NATS JetStream (V02/V03 verified).
/// One stream, agent.gpt / agent.muse subjects, per-target durable
/// pull consumer, max_ack_pending=1 for redelivery FIFO.
pub const MAX_ACK_PENDING: i64 = 1;
pub struct Channel {
    js: jetstream::Context,
}
impl Channel {
    pub async fn connect(url: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let client = async_nats::connect(url).await?;
        let js = jetstream::new(client);
        js.get_or_create_stream(StreamConfig {
            name: "AGENT".into(),
            subjects: vec!["agent.gpt".into(), "agent.muse".into()],
            ..Default::default()
        })
        .await?;
        Ok(Self { js })
    }
    pub async fn publish(
        &self,
        target: &str,
        body: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.js
            .publish(format!("agent.{target}"), body.to_string().into())
            .await?
            .await?;
        Ok(())
    }
    pub async fn consumer(
        &self,
        target: &str,
    ) -> Result<jetstream::consumer::PullConsumer, Box<dyn std::error::Error>> {
        let stream = self.js.get_stream("AGENT").await?;
        Ok(stream
            .get_or_create_consumer(
                &format!("{target}-durable"),
                PullConfig {
                    durable_name: Some(format!("{target}-durable")),
                    filter_subject: format!("agent.{target}"),
                    max_ack_pending: MAX_ACK_PENDING,
                    ack_wait: std::time::Duration::from_secs(2),
                    ..Default::default()
                },
            )
            .await?)
    }
}
impl Channel {
    pub async fn consumer_info(&self, target: &str) -> Option<(u64, usize)> {
        let Ok(stream) = self.js.get_stream("AGENT").await else {
            return None;
        };
        match stream.consumer_info(&format!("{target}-durable")).await {
            Ok(info) => Some((info.num_pending, info.num_ack_pending)),
            Err(_) => None,
        }
    }
}
pub async fn next_body(
    c: &jetstream::consumer::PullConsumer,
) -> Option<(String, jetstream::Message)> {
    let mut batch = c
        .fetch()
        .max_messages(1)
        .expires(std::time::Duration::from_secs(1))
        .messages()
        .await
        .ok()?;
    let msg = tokio::time::timeout(std::time::Duration::from_secs(2), batch.next())
        .await
        .ok()??
        .ok()?;
    Some((String::from_utf8_lossy(&msg.payload).into_owned(), msg))
}
#[cfg(test)]
mod tests {
    #[test]
    fn ack_pending_one() {
        assert_eq!(super::MAX_ACK_PENDING, 1);
    }
}
