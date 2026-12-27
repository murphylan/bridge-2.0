use async_nats::jetstream::{
    self,
    consumer::pull::Config as PullConfig,
    consumer::{AckPolicy, DeliverPolicy, ReplayPolicy},
    stream::Config as StreamConfig,
    stream::{DeleteMessageErrorKind, RawMessageErrorKind, RetentionPolicy},
};
use futures::StreamExt;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
/// Message Channel (0207): real NATS JetStream (V02/V03 verified).
/// One stream, agent.gpt / agent.muse subjects, per-target durable
/// pull consumer, max_ack_pending=1 for redelivery FIFO.
/// D01-D05: every network operation is bounded; empty queue is
/// distinguished from a real connection error.
pub const MAX_ACK_PENDING: i64 = 1;
pub const NET_LIMIT: Duration = Duration::from_secs(5);
/// Issue42: a fetch that cannot start because a clear holds the
/// per-target fetch gate. Deliver treats this as Waiting, never error.
pub const FETCH_BUSY: &str = "fetch_busy";
const CLEAR_BUDGET: Duration = Duration::from_secs(25);
const GATE_WAIT: Duration = Duration::from_secs(3);
/// G1: after a delete request whose response was lost/timed out, the
/// fetch gates stay held until lookup proves the sequence absent.
/// The report is returned after this window; gate holding continues
/// in the spawned clear task until absence is proven.
const RECONCILE_WINDOW: Duration = Duration::from_secs(10);
const RECONCILE_POLL: Duration = Duration::from_millis(500);
const TARGETS: [&str; 2] = ["gpt", "muse"];

#[derive(Clone, Debug, Default, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearDirection {
    pub target: String,
    pub cleared: u64,
    pub retained_taken: u64,
    pub remaining: u64,
    pub new_after_cutoff: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearReport {
    /// complete | complete_with_retained | partial | unknown | busy | refused.
    /// complete means untaken candidates cleared and nothing retained;
    /// complete_with_retained means untaken candidates cleared while
    /// taken/in-flight messages remain (Murphy-approved boundary).
    pub status: String,
    pub reason: Option<String>,
    pub cutoff: u64,
    pub directions: Vec<ClearDirection>,
    pub cleared_total: u64,
    pub retained_taken_total: u64,
    pub remaining_total: u64,
    pub new_after_cutoff_total: u64,
}

impl ClearReport {
    fn early(status: &str, reason: &str) -> Self {
        Self {
            status: status.into(),
            reason: Some(reason.into()),
            directions: TARGETS
                .iter()
                .map(|t| ClearDirection { target: t.to_string(), ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }
    fn finish(&mut self) {
        self.cleared_total = self.directions.iter().map(|d| d.cleared).sum();
        self.retained_taken_total = self.directions.iter().map(|d| d.retained_taken).sum();
        self.remaining_total = self.directions.iter().map(|d| d.remaining).sum();
        self.new_after_cutoff_total =
            self.directions.iter().map(|d| d.new_after_cutoff).sum();
    }
}

pub struct Channel {
    js: jetstream::Context,
    stream_name: String,
    fetch_gates: [Arc<tokio::sync::Mutex<()>>; 2],
    clear_mutex: Arc<tokio::sync::Mutex<()>>,
}
impl Channel {
    pub async fn connect(url: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Self::connect_stream(url, "AGENT").await
    }
    /// Same construction with an explicit stream name; production uses
    /// AGENT, isolated acceptance uses its own stream. No second
    /// connection is created for clearing.
    pub async fn connect_stream(
        url: &str,
        stream_name: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let url = url.to_string();
        let name = stream_name.to_string();
        let js = tokio::time::timeout(NET_LIMIT, async {
            let client = async_nats::connect(&url).await?;
            let js = jetstream::new(client);
            js.get_or_create_stream(StreamConfig {
                name: name.clone(),
                subjects: vec!["agent.gpt".into(), "agent.muse".into()],
                ..Default::default()
            })
            .await?;
            Ok::<_, Box<dyn std::error::Error>>(js)
        })
        .await
        .map_err(|_| "channel connect timeout")??;
        Ok(Self {
            js,
            stream_name: name,
            fetch_gates: [
                Arc::new(tokio::sync::Mutex::new(())),
                Arc::new(tokio::sync::Mutex::new(())),
            ],
            clear_mutex: Arc::new(tokio::sync::Mutex::new(())),
        })
    }
    fn gate(&self, target: &str) -> &Arc<tokio::sync::Mutex<()>> {
        &self.fetch_gates[if target == "gpt" { 0 } else { 1 }]
    }
    /// Gated fetch: the gate is held only while starting/awaiting the
    /// pull, never during send. While a clear holds both gates a new
    /// pull does not start (FETCH_BUSY); publishes and ACKs proceed.
    pub async fn fetch_next(
        &self,
        target: &str,
        c: &jetstream::consumer::PullConsumer,
    ) -> Result<Option<(String, jetstream::Message)>, String> {
        let _guard = self
            .gate(target)
            .try_lock()
            .map_err(|_| FETCH_BUSY.to_string())?;
        next_body(c).await
    }
    pub async fn publish(
        &self,
        target: &str,
        body: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        tokio::time::timeout(NET_LIMIT, async {
            let ack = self.js
                .publish(format!("agent.{target}"), body.to_string().into())
                .await?
                .await?;
            let id = format!("{target}:{}", ack.sequence);
            crate::telemetry::record("published", if target == "gpt" { "muse" } else { "gpt" }, Some(target), Some(&id), None);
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
            let stream = self.js.get_stream(&self.stream_name).await?;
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
            let stream = self.js.get_stream(&self.stream_name).await.ok()?;
            stream
                .consumer_info(&format!("{target}-durable"))
                .await
                .ok()
        })
        .await
        .ok()?;
        info.map(|i| (i.num_pending, i.num_ack_pending as u64))
    }

    /// Issue42 global pending clear (C01/C02 POC-proven mechanism):
    /// per-sequence native delete of provably untaken candidates only
    /// (H_t < seq <= cutoff, exact subject). Taken/in-flight, history
    /// and post-cutoff messages are retained; no ACK is sent and no
    /// local state is rewritten. Any precondition mismatch refuses
    /// with zero deletes; mid-operation failure reports partial or
    /// unknown from authoritative readback, never full success.
    /// `local_max` returns the highest local Runtime state sequence
    /// per target: outer None means local state is unknown (runtime
    /// missing or state load failed) and refuses fail-closed; inner
    /// None means no local sequence; a value beyond the broker
    /// delivered watermark is a conflict and refuses.
    /// G1: the work runs in a spawned task owning the clear mutex and
    /// fetch gates, so HTTP caller cancellation/timeout cannot release
    /// the gates while a delete request may still be processed by the
    /// broker. An unresolved delete (response lost/timed out) keeps
    /// the gates held until lookup proves the sequence absent.
    pub async fn clear_pending(
        self: &Arc<Self>,
        local_max: Arc<dyn Fn(&str) -> Option<Option<u64>> + Send + Sync>,
    ) -> ClearReport {
        self.clear_pending_with(local_max, CLEAR_BUDGET, RECONCILE_WINDOW)
            .await
    }
    /// Same operation with explicit finite budget/reconcile window
    /// (isolated acceptance uses short values against a fault proxy).
    pub async fn clear_pending_with(
        self: &Arc<Self>,
        local_max: Arc<dyn Fn(&str) -> Option<Option<u64>> + Send + Sync>,
        budget: Duration,
        reconcile_window: Duration,
    ) -> ClearReport {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let me = self.clone();
        tokio::spawn(async move {
            me.clear_task(local_max, budget, reconcile_window, tx).await
        });
        rx.await
            .unwrap_or_else(|_| ClearReport::early("unknown", "clear_task_lost"))
    }
    async fn clear_task(
        self: Arc<Self>,
        local_max: Arc<dyn Fn(&str) -> Option<Option<u64>> + Send + Sync>,
        budget: Duration,
        reconcile_window: Duration,
        tx: tokio::sync::oneshot::Sender<ClearReport>,
    ) {
        let Ok(_clear_guard) = self.clear_mutex.clone().try_lock_owned() else {
            let _ = tx.send(ClearReport::early("busy", "clear_in_progress"));
            return;
        };
        // Fetch-exclusive boundary: short bounded wait for in-progress
        // fetches (each <=2s); only starting a new pull is blocked.
        let gates = tokio::time::timeout(GATE_WAIT, async {
            let g = self.fetch_gates[0].clone().lock_owned().await;
            let m = self.fetch_gates[1].clone().lock_owned().await;
            (g, m)
        })
        .await;
        let Ok(_gates) = gates else {
            let _ = tx.send(ClearReport::early("busy", "fetch_in_progress"));
            return;
        };
        let deadline = Instant::now() + budget;
        let (mut rep, unresolved) = match self
            .clear_inner(&*local_max, deadline, reconcile_window)
            .await
        {
            Ok(pair) => pair,
            Err(rep) => (rep, None),
        };
        rep.finish();
        if let Some((stream, seq)) = unresolved {
            if reconcile_absent(&stream, seq, reconcile_window).await {
                if rep.status == "unknown" {
                    rep.status = "partial".into();
                    rep.reason = Some("delete_timeout_reconciled".into());
                }
                let _ = tx.send(rep);
                return;
            }
            rep.status = "unknown".into();
            rep.reason = Some("delete_unresolved_gate_held".into());
            let _ = tx.send(rep);
            // Fail closed: deliver stays Waiting (fetch_busy) and a
            // second clear stays busy until the broker state proves
            // the unresolved sequence absent. No blind retry/delete.
            reconcile_absent(&stream, seq, Duration::from_secs(86_400)).await;
            return;
        }
        let _ = tx.send(rep);
    }

    async fn clear_inner(
        &self,
        local_max: &(dyn Fn(&str) -> Option<Option<u64>> + Send + Sync),
        deadline: Instant,
        reconcile_window: Duration,
    ) -> Result<(ClearReport, Option<(jetstream::stream::Stream, u64)>), ClearReport> {
        let unknown = |reason: &str| ClearReport::early("unknown", reason);
        let refused = |reason: &str| ClearReport::early("refused", reason);
        let mut stream = bounded(deadline, self.js.get_stream(&self.stream_name))
            .await
            .ok_or_else(|| unknown("stream_unreachable"))?
            .map_err(|_| unknown("stream_unreachable"))?;
        let info = bounded(deadline, stream.info())
            .await
            .ok_or_else(|| unknown("stream_info_timeout"))?
            .map_err(|_| unknown("stream_info_failed"))?
            .clone();
        let subjects: BTreeSet<&str> =
            info.config.subjects.iter().map(|s| s.as_str()).collect();
        if info.config.name != self.stream_name
            || subjects != BTreeSet::from(["agent.gpt", "agent.muse"])
            || info.config.retention != RetentionPolicy::Limits
        {
            return Err(refused("stream_config_mismatch"));
        }
        let cutoff = info.state.last_sequence;
        // Exactly the two expected durables, nothing else consuming.
        let mut names = BTreeSet::new();
        {
            let mut it = stream.consumer_names();
            loop {
                match bounded(deadline, it.next()).await {
                    Some(Some(Ok(n))) => {
                        names.insert(n);
                    }
                    Some(Some(Err(_))) => return Err(unknown("consumer_list_failed")),
                    Some(None) => break,
                    None => return Err(unknown("consumer_list_timeout")),
                }
            }
        }
        if names
            != TARGETS
                .iter()
                .map(|t| format!("{t}-durable"))
                .collect::<BTreeSet<_>>()
        {
            return Err(refused("consumer_set_mismatch"));
        }
        // Snapshot per-target delivered watermark H_t and counts.
        let mut snap = Vec::new();
        for t in TARGETS {
            let ci = bounded(deadline, stream.consumer_info(&format!("{t}-durable")))
                .await
                .ok_or_else(|| unknown("consumer_info_timeout"))?
                .map_err(|_| unknown("consumer_info_failed"))?;
            if ci.config.max_ack_pending != MAX_ACK_PENDING
                || ci.config.filter_subject != format!("agent.{t}")
                || ci.config.durable_name.as_deref() != Some(&format!("{t}-durable"))
                || ci.config.ack_policy != AckPolicy::Explicit
                || ci.config.deliver_policy != DeliverPolicy::All
                || ci.config.replay_policy != ReplayPolicy::Instant
                || ci.config.ack_wait != Duration::from_secs(2)
            {
                return Err(refused("consumer_config_mismatch"));
            }
            if ci.num_waiting > 0 {
                return Err(refused("pull_waiting"));
            }
            let h = ci.delivered.stream_sequence;
            match local_max(t) {
                // G2 fail closed: runtime missing or local state load
                // failed means taken/in-flight cannot be verified.
                None => return Err(refused("local_state_unknown")),
                Some(Some(seq)) if seq > h => {
                    return Err(refused("local_state_beyond_broker"))
                }
                _ => {}
            }
            snap.push((t, h, ci.num_pending, ci.num_ack_pending as u64));
        }
        // Enumerate subject-verified untaken candidates (H_t, cutoff].
        let mut candidates: Vec<Vec<u64>> = Vec::new();
        for (t, h, pending, _) in &snap {
            let found = enumerate(&stream, &format!("agent.{t}"), h + 1, cutoff, deadline)
                .await
                .map_err(|_| unknown("enumerate_failed"))?;
            if found.len() as u64 > *pending {
                return Err(refused("candidate_count_conflict"));
            }
            candidates.push(found);
        }
        // Native per-sequence delete, candidates only, within budget.
        let mut rep = ClearReport {
            status: "complete".into(),
            cutoff,
            directions: snap
                .iter()
                .map(|(t, _, _, ack)| ClearDirection {
                    target: t.to_string(),
                    retained_taken: *ack,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut failure: Option<&str> = None;
        let mut unresolved: Option<u64> = None;
        'delete: for (idx, seqs) in candidates.iter().enumerate() {
            for seq in seqs {
                if Instant::now() >= deadline {
                    failure = Some("budget_exceeded");
                    break 'delete;
                }
                match bounded(deadline, stream.delete_message(*seq)).await {
                    Some(Ok(true)) => rep.directions[idx].cleared += 1,
                    Some(Ok(false)) => {
                        failure = Some("delete_not_confirmed");
                        break 'delete;
                    }
                    Some(Err(e))
                        if matches!(e.kind(), DeleteMessageErrorKind::JetStream(_)) =>
                    {
                        // Broker answered: operation ended, not unresolved.
                        failure = Some("delete_failed");
                        break 'delete;
                    }
                    Some(Err(_)) => {
                        // Request/timeout error: broker may still
                        // process the delete; gates stay held (G1).
                        failure = Some("delete_unresolved");
                        unresolved = Some(*seq);
                        break 'delete;
                    }
                    None => {
                        failure = Some("delete_timeout");
                        unresolved = Some(*seq);
                        break 'delete;
                    }
                }
            }
        }
        // Authoritative readback: a candidate counts cleared only when
        // lookup proves it absent; present or unproven counts remaining.
        // With an unresolved delete, readback gets the reconcile
        // window beyond the delete budget before reporting.
        let deadline = if unresolved.is_some() {
            deadline + reconcile_window
        } else {
            deadline
        };
        let mut readback_failed = false;
        for (idx, seqs) in candidates.iter().enumerate() {
            let mut proven_cleared = 0u64;
            let mut remaining = 0u64;
            for seq in seqs {
                match bounded(deadline, stream.get_raw_message(*seq)).await {
                    Some(Ok(_)) => remaining += 1,
                    Some(Err(e))
                        if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) =>
                    {
                        proven_cleared += 1;
                    }
                    _ => {
                        remaining += 1;
                        readback_failed = true;
                    }
                }
            }
            rep.directions[idx].cleared = proven_cleared;
            rep.directions[idx].remaining = remaining;
        }
        // Post-cutoff publishes are retained; count them per direction.
        if let Ok(after) = bounded(deadline, stream.info()).await
            .ok_or(())
            .and_then(|r| r.map_err(|_| ()))
            .map(|i| i.clone())
        {
            for (idx, t) in TARGETS.iter().enumerate() {
                match enumerate(
                    &stream,
                    &format!("agent.{t}"),
                    cutoff + 1,
                    after.state.last_sequence,
                    deadline,
                )
                .await
                {
                    Ok(found) => rep.directions[idx].new_after_cutoff = found.len() as u64,
                    Err(_) => readback_failed = true,
                }
            }
        } else {
            readback_failed = true;
        }
        rep.finish();
        rep.status = if readback_failed {
            rep.reason = Some("readback_unproven".into());
            "unknown".into()
        } else if let Some(reason) = failure {
            rep.reason = Some(reason.into());
            if rep.cleared_total > 0 || rep.remaining_total > 0 {
                "partial".into()
            } else {
                "unknown".into()
            }
        } else if rep.remaining_total > 0 {
            rep.reason = Some("remaining_candidates".into());
            "partial".into()
        } else if rep.retained_taken_total > 0 {
            "complete_with_retained".into()
        } else {
            "complete".into()
        };
        Ok((rep, unresolved.map(|seq| (stream, seq))))
    }
}

/// Poll lookup until the sequence is proven absent (typed
/// NoMessageFound) or the window expires. Present/error/timeout
/// never prove absence.
async fn reconcile_absent(
    stream: &jetstream::stream::Stream,
    seq: u64,
    window: Duration,
) -> bool {
    let end = Instant::now() + window;
    loop {
        match tokio::time::timeout(NET_LIMIT, stream.get_raw_message(seq)).await {
            Ok(Err(e)) if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) => {
                return true
            }
            _ => {}
        }
        if Instant::now() >= end {
            return false;
        }
        tokio::time::sleep(RECONCILE_POLL.min(end - Instant::now())).await;
    }
}

fn remaining_budget(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now()).min(NET_LIMIT)
}

async fn bounded<T, F: std::future::Future<Output = T>>(
    deadline: Instant,
    fut: F,
) -> Option<T> {
    let budget = remaining_budget(deadline);
    if budget.is_zero() {
        return None;
    }
    tokio::time::timeout(budget, fut).await.ok()
}

/// Existing sequences of one exact subject in [from, to], via the
/// locked client's subject+sequence lookup. Only a typed
/// NoMessageFound means absent; any other error fails the scan.
async fn enumerate(
    stream: &jetstream::stream::Stream,
    subject: &str,
    from: u64,
    to: u64,
    deadline: Instant,
) -> Result<Vec<u64>, ()> {
    let mut found = Vec::new();
    let mut start = from;
    while start <= to {
        match bounded(
            deadline,
            stream.get_first_raw_message_by_subject(subject.to_string(), start),
        )
        .await
        {
            Some(Ok(m)) => {
                if m.sequence > to {
                    break;
                }
                if m.subject.as_str() != subject || m.sequence < start {
                    return Err(());
                }
                found.push(m.sequence);
                start = m.sequence + 1;
            }
            Some(Err(e)) if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) => {
                break;
            }
            _ => return Err(()),
        }
    }
    Ok(found)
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
    #[test]
    fn early_report_is_zero_delete() {
        let rep = super::ClearReport::early("busy", "fetch_in_progress");
        assert_eq!(rep.cleared_total, 0);
        assert_eq!(rep.directions.len(), 2);
    }
}
