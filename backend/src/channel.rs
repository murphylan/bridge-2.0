use async_nats::jetstream::{
    self, consumer::pull::Config as PullConfig, stream::Config as StreamConfig,
};
use futures::StreamExt;
use std::time::Duration;
/// Message Channel (0207): real NATS JetStream (V02/V03 verified).
/// One stream, agent.gpt / agent.muse subjects, per-target durable
/// pull consumer, max_ack_pending=1 for redelivery FIFO.
/// D01-D05: every network operation is bounded; empty queue is
/// distinguished from a real connection error.
pub const MAX_ACK_PENDING: i64 = 1;
pub const NET_LIMIT: Duration = Duration::from_secs(5);
pub struct Channel {
    js: jetstream::Context,
}
impl Channel {
    pub async fn connect(url: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let url = url.to_string();
        let js = tokio::time::timeout(NET_LIMIT, async {
            let client = async_nats::connect(&url).await?;
            let js = jetstream::new(client);
            js.get_or_create_stream(StreamConfig {
                name: "AGENT".into(),
                subjects: vec!["agent.gpt".into(), "agent.muse".into()],
                ..Default::default()
            })
            .await?;
            Ok::<_, Box<dyn std::error::Error>>(js)
        })
        .await
        .map_err(|_| "channel connect timeout")??;
        Ok(Self { js })
    }
    pub async fn publish(
        &self,
        target: &str,
        body: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        tokio::time::timeout(NET_LIMIT, async {
            let ack = self
                .js
                .publish(format!("agent.{target}"), body.to_string().into())
                .await?
                .await?;
            let id = format!("{target}:{}", ack.sequence);
            crate::telemetry::record(
                "published",
                if target == "gpt" { "muse" } else { "gpt" },
                Some(target),
                Some(&id),
                None,
            );
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await
        .map_err(|_| "publish timeout")??;
        Ok(())
    }
    pub async fn consumer(
        &self,
        target: &str,
    ) -> Result<jetstream::consumer::PullConsumer, Box<dyn std::error::Error>> {
        tokio::time::timeout(NET_LIMIT, async {
            let stream = self.js.get_stream("AGENT").await?;
            Ok::<_, Box<dyn std::error::Error>>(
                stream
                    .get_or_create_consumer(
                        &format!("{target}-durable"),
                        PullConfig {
                            durable_name: Some(format!("{target}-durable")),
                            filter_subject: format!("agent.{target}"),
                            max_ack_pending: MAX_ACK_PENDING,
                            ack_wait: Duration::from_secs(2),
                            ..Default::default()
                        },
                    )
                    .await?,
            )
        })
        .await
        .map_err(|_| "consumer timeout")?
    }
    /// Actual backlog counts; None means the query itself failed.
    pub async fn consumer_info(&self, target: &str) -> Option<(u64, u64)> {
        let info = tokio::time::timeout(NET_LIMIT, async {
            let stream = self.js.get_stream("AGENT").await.ok()?;
            stream
                .consumer_info(&format!("{target}-durable"))
                .await
                .ok()
        })
        .await
        .ok()?;
        info.map(|i| (i.num_pending, i.num_ack_pending as u64))
    }
}
/// Whole fetch bounded at 2s (server expires=1s). Ok(None) is an
/// empty queue; Err is a real network/consumer failure.
pub async fn next_body(
    c: &jetstream::consumer::PullConsumer,
) -> Result<Option<(String, jetstream::Message)>, String> {
    let fetched = tokio::time::timeout(Duration::from_secs(2), async {
        let mut batch = c
            .fetch()
            .max_messages(1)
            .expires(Duration::from_secs(1))
            .messages()
            .await
            .map_err(|e| e.to_string())?;
        match batch.next().await {
            Some(Ok(msg)) => Ok(Some(msg)),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    })
    .await;
    match fetched {
        Ok(Ok(Some(msg))) => Ok(Some((
            String::from_utf8_lossy(&msg.payload).into_owned(),
            msg,
        ))),
        Ok(Ok(None)) => Ok(None),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("fetch_timeout".into()),
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn ack_pending_one() {
        assert_eq!(super::MAX_ACK_PENDING, 1);
    }
}
