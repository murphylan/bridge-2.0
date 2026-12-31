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
/// G1 frozen marker hooks (Murphy-approved minimal adjustment):
/// Runtime authoritative state file records one clear-intent before
/// native delete; unresolved deletes keep the marker, not a long
/// gate lock. Short fetch exclusion ends with the bounded request.
#[derive(Clone)]
pub struct ClearHooks {
    pub local_max: Arc<dyn Fn(&str) -> Option<Option<u64>> + Send + Sync>,
    pub record_intent:
        Arc<dyn Fn(&str, u64, &str, &str) -> bool + Send + Sync>,
    pub resolve_intent:
        Arc<dyn Fn(&str, u64, &str, &str) -> bool + Send + Sync>,
    pub pending_intents:
        Arc<dyn Fn() -> Option<Vec<(String, u64, String, String)>> + Send + Sync>,
}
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

/// Producer recovery uses the actual broker generation and configured dedup window.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(crate) struct PublishStream {
    pub name: String,
    pub created: String,
    pub duplicate_window_ms: u64,
    pub last_sequence: u64,
}
impl PublishStream {
    pub(crate) fn same_generation(&self, other: &Self) -> bool {
        self.name == other.name && self.created == other.created
    }
}

#[derive(Debug)]
pub(crate) struct PublishReceipt {
    pub stream: String,
    pub sequence: u64,
    pub duplicate: bool,
}

pub struct Channel {
    js: jetstream::Context,
    stream_name: String,
    fetch_gates: [Arc<tokio::sync::Mutex<()>>; 2],
    clear_mutex: Arc<tokio::sync::Mutex<()>>,
}
impl Channel {
    pub async fn connect(url: &str, token: &str) -> Result<Self, Box<dyn std::error::Error>> {
        if token.trim().is_empty() {
            return Err("nats credential required".into());
        }
        Self::connect_stream(url, "AGENT", Some(token)).await
    }
    /// Same construction with an explicit stream name; production uses
    /// AGENT, isolated acceptance uses its own stream. No second
    /// connection is created for clearing.
    /// token=None is an explicit isolated-test fixture only; production
    /// connect() always requires a token (A07, no unauth fallback).
    pub async fn connect_stream(
        url: &str,
        stream_name: &str,
        token: Option<&str>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let url = url.to_string();
        let name = stream_name.to_string();
        if matches!(token, Some(t) if t.trim().is_empty()) {
            return Err("nats credential required".into());
        }
        let token = token.map(|t| t.to_string());
        let js = tokio::time::timeout(NET_LIMIT, async {
            let client = match &token {
                Some(t) => async_nats::ConnectOptions::with_token(t.clone())
                    .connect(&url).await?,
                None => async_nats::connect(&url).await?,
            };
            // A07 round2: a valid local token against a legacy
            // unauthenticated server must fail closed. Verify the
            // server INFO actually requires auth before creating
            // the stream / starting PM. None is isolated-fixture only.
            if token.is_some() && !client.server_info().auth_required {
                return Err("nats server does not require authentication".into());
            }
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
    pub async fn history_present(&self) -> Result<bool, Box<dyn std::error::Error>> {
        let mut stream = self.js.get_stream(&self.stream_name).await?;
        let info = stream.info().await?;
        Ok(info.state.messages > 0 || info.state.last_sequence > 0)
    }
    pub async fn purge_acked_history(&self, protected: &std::collections::HashSet<u64>) -> Result<u64, Box<dyn std::error::Error>> {
        let mut stream = self.js.get_stream(&self.stream_name).await?;
        // Fresh install: no messages and no consumers yet is a
        // valid empty history, not a cleanup failure.
        let info = stream.info().await?;
        if info.state.messages == 0 && info.state.last_sequence == 0 { return Ok(0); }
        // Per-direction cleanup: each message is judged against
        // its own subject consumer ACK floor, so one direction's
        // lag never retains the other direction's closed history.
        // Protected seqs and seqs above their floor are retained;
        // unknown subjects are retained.
        let mut floors = std::collections::HashMap::new();
        for target in ["gpt", "muse"] {
            let ci = stream.consumer_info(&format!("{target}-durable")).await?;
            floors.insert(format!("agent.{target}"), ci.ack_floor.stream_sequence);
        }
        let max_floor = floors.values().copied().max().unwrap_or(0);
        if max_floor == 0 { return Ok(0); }
        let mut deleted = 0u64;
        for seq in 1..=max_floor {
            if protected.contains(&seq) { continue; }
            // Repeat init: already-deleted seqs are absent, and
            // delete_message on them errors (10057) instead of
            // returning false. Skip only provably absent seqs;
            // every other error still propagates.
            let msg = match stream.get_raw_message(seq).await {
                Ok(m) => m,
                Err(e) if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) => continue,
                Err(e) => return Err(Box::new(e)),
            };
            match floors.get(msg.subject.as_str()) {
                Some(&floor) if seq <= floor => {}
                _ => continue,
            }
            if stream.delete_message(seq).await? { deleted += 1; }
        }
        Ok(deleted)
    }
    pub async fn fetch_next(
        &self,
        target: &str,
        c: &jetstream::consumer::PullConsumer,
    ) -> Result<Option<(String, jetstream::Message)>, String> {
        let _guard = self.try_fetch_guard(target)?;
        next_body(c).await
    }
    /// F2: caller holds the fetch gate across fetch + protected
    /// state decision, so a clear cannot resolve a marker between
    /// pull return and the deliver decision for the held message.
    pub fn try_fetch_guard(
        &self,
        target: &str,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
        self.gate(target)
            .clone()
            .try_lock_owned()
            .map_err(|_| FETCH_BUSY.to_string())
    }
    pub async fn fetch_next_held(
        &self,
        target: &str,
        c: &jetstream::consumer::PullConsumer,
        _guard: &tokio::sync::OwnedMutexGuard<()>,
    ) -> Result<Option<(String, jetstream::Message)>, String> {
        let _ = target;
        next_body(c).await
    }
    pub async fn publish(
        &self,
        target: &str,
        body: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.publish_from(target, body, if target == "gpt" { "muse" } else { "gpt" })
            .await
    }
    /// Publish with an explicit source. Tool receipts use
    /// "executor" so they are never recorded as the peer Agent's
    /// speech. Ok means broker PubAck (queued), not Agent delivery.
    pub(crate) async fn publish_with_id(
        &self,
        target: &str,
        body: &str,
        source: &str,
        msg_id: &str,
    ) -> Result<PublishReceipt, Box<dyn std::error::Error>> {
        self.publish_inner(target, body, source, Some(msg_id)).await
    }
    pub async fn publish_from(
        &self,
        target: &str,
        body: &str,
        source: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.publish_inner(target, body, source, None).await.map(|_| ())
    }
    async fn publish_inner(
        &self,
        target: &str,
        body: &str,
        source: &str,
        msg_id: Option<&str>,
    ) -> Result<PublishReceipt, Box<dyn std::error::Error>> {
        let mut headers = async_nats::HeaderMap::new();
        if let Some(id) = msg_id {
            headers.insert("Nats-Msg-Id", id);
            // Keep a non-reserved correlation header for positive
            // persisted-message readback. It is the SAME occurrence
            // ID, not a second dedup mechanism or message identity.
            headers.insert("Bridge-Capture-Id", id);
            headers.insert("Nats-Expected-Stream", self.stream_name.as_str());
        }
        tokio::time::timeout(NET_LIMIT, async {
            let ack = self.js
                .publish_with_headers(format!("agent.{target}"), headers, body.to_string().into())
                .await?
                .await?;
            if ack.stream != self.stream_name {
                return Err("publish stream mismatch".into());
            }
            if !ack.duplicate {
                let id = format!("{target}:{}", ack.sequence);
                crate::telemetry::record("published", source, Some(target), Some(&id), None);
            }
            Ok(PublishReceipt { stream: ack.stream, sequence: ack.sequence, duplicate: ack.duplicate })
        })
        .await
        .map_err(|_| "publish timeout")?
    }

    pub(crate) async fn publish_stream(&self) -> Option<PublishStream> {
        let deadline = Instant::now() + NET_LIMIT;
        let mut stream = bounded(deadline, self.js.get_stream(&self.stream_name)).await?.ok()?;
        let info = bounded(deadline, stream.info()).await?.ok()?;
        if info.config.name != self.stream_name { return None; }
        Some(PublishStream {
            name: info.config.name.clone(),
            created: info.created.unix_timestamp_nanos().to_string(),
            duplicate_window_ms: u64::try_from(info.config.duplicate_window.as_millis()).ok()?,
            last_sequence: info.state.last_sequence,
        })
    }

    /// Positive readback only: expiry, deletion, timeout or a replaced
    /// stream never prove a publish was absent. Do not consume or ACK.
    pub(crate) async fn find_publish(
        &self, original: &PublishStream, target: &str, id: &str, body: &str,
    ) -> Option<u64> {
        let deadline = Instant::now() + NET_LIMIT;
        let mut stream = bounded(deadline, self.js.get_stream(&self.stream_name)).await?.ok()?;
        let info = bounded(deadline, stream.info()).await?.ok()?;
        if info.config.name != original.name ||
            info.created.unix_timestamp_nanos().to_string() != original.created {
            eprintln!("capture readback failed reason=stream_identity");
            return None;
        }
        let cutoff = info.state.last_sequence;
        let subject = format!("agent.{target}");
        let mut seq = original.last_sequence.checked_add(1)?;
        // Use the existing exact-sequence GET path, rather than
        // treating subject-query failures as absence. This is a
        // bounded read-only walk of the actual stored sequence range.
        while seq <= cutoff {
            let msg = match bounded(deadline, stream.get_raw_message(seq)).await {
                Some(Ok(msg)) => msg,
                Some(Err(e)) if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) => {
                    seq = seq.checked_add(1)?;
                    continue;
                }
                _ => {
                    eprintln!("capture readback failed reason=raw_get");
                    return None;
                }
            };
            if msg.sequence != seq { return None; }
            if msg.subject.as_str() == subject {
                // Header names can be normalized by the wire parser.
                // A matching ID must be present, and any second ID
                // header must agree. Never match on body alone.
                let mut matching = false;
                let mut conflicting = false;
                for (name, values) in msg.headers.iter() {
                    let name: &str = name.as_ref();
                    if name.eq_ignore_ascii_case("Nats-Msg-Id") ||
                        name.eq_ignore_ascii_case("Bridge-Capture-Id") {
                        for value in values {
                            if value.as_str() == id { matching = true; }
                            else { conflicting = true; }
                        }
                    }
                }
                if matching {
                    if conflicting || &msg.payload[..] != body.as_bytes() {
                        eprintln!("capture readback failed reason=identity_conflict");
                        return None;
                    }
                    let info = bounded(deadline, stream.info()).await?.ok()?;
                    return (info.config.name == original.name &&
                        info.created.unix_timestamp_nanos().to_string() == original.created).then_some(seq);
                }
            }
            seq = seq.checked_add(1)?;
        }
        eprintln!("capture readback failed reason=id_not_found");
        None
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
    /// 3.12B read-only backlog peek: freeze cutoff=last_sequence,
    /// walk raw messages from head_seq, collect same-subject
    /// (seq,body) in stream order. Never consumes or ACKs.
    /// None on any identity/config/ack-floor/decode ambiguity:
    /// caller must not batch, split, truncate or clear.
    pub async fn peek_backlog(&self,target:&str,head_seq:u64)
        -> Option<(String,u64,Vec<(u64,String)>)> {
        let deadline=Instant::now()+NET_LIMIT;
        let mut stream=bounded(deadline,self.js.get_stream(&self.stream_name)).await?.ok()?;
        let info=bounded(deadline,stream.info()).await?.ok()?;
        if info.config.name!=self.stream_name { return None; }
        let created=info.created.unix_timestamp_nanos().to_string();
        let cutoff=info.state.last_sequence;
        if head_seq>cutoff { return None; }
        let ci=bounded(deadline,stream.consumer_info(
            &format!("{target}-durable"))).await?.ok()?;
        if ci.config.max_ack_pending!=MAX_ACK_PENDING
            || ci.config.filter_subject!=format!("agent.{target}")
            || ci.delivered.stream_sequence<head_seq { return None; }
        let subject=format!("agent.{target}");
        let mut out=Vec::new(); let mut seq=head_seq;
        while seq<=cutoff {
            if seq-head_seq>10_000 { return None; }
            match bounded(deadline,stream.get_raw_message(seq)).await {
                Some(Ok(raw))=>{
                    if raw.sequence!=seq { return None; }
                    if raw.subject.as_str()==subject {
                        out.push((seq,String::from_utf8(
                            raw.payload.to_vec()).ok()?));
                    }
                }
                Some(Err(e)) if matches!(e.kind(),
                    RawMessageErrorKind::NoMessageFound)=>{}
                _=>return None,
            }
            seq=seq.checked_add(1)?;
        }
        if out.first().map(|m|m.0)!=Some(head_seq) { return None; }
        // Stream generation must not change during the walk.
        let info2=bounded(deadline,stream.info()).await?.ok()?;
        if info2.created.unix_timestamp_nanos().to_string()!=created {
            return None;
        }
        Some((created,cutoff,out))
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

    /// Single bounded readback for clear-intent recovery: true only
    /// on typed absent with exact stream identity match.
    pub async fn message_absent(&self, seq: u64, stream: &str, created: &str) -> bool {
        if stream != self.stream_name {
            return false;
        }
        let Ok(s) = tokio::time::timeout(NET_LIMIT, self.js.get_stream(stream)).await
        else {
            return false;
        };
        let Ok(mut s) = s else { return false };
        let Ok(Ok(info)) = tokio::time::timeout(NET_LIMIT, s.info()).await else {
            return false;
        };
        if info.config.name != stream || info.created.unix_timestamp_nanos().to_string() != created {
            return false;
        }
        matches!(
            tokio::time::timeout(NET_LIMIT, s.get_raw_message(seq)).await,
            Ok(Err(e)) if matches!(e.kind(), RawMessageErrorKind::NoMessageFound)
        )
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
    /// G1: spawned task owns clear mutex + fetch gates only for the
    /// short bounded request; HTTP cancellation cannot interrupt the
    /// marker/delete sequence. Unresolved delete keeps the persisted
    /// marker (deliver blocks that seq), gates release on return.
    pub async fn clear_pending(self: &Arc<Self>, hooks: ClearHooks) -> ClearReport {
        self.clear_pending_with(hooks, CLEAR_BUDGET).await
    }
    pub async fn clear_pending_with(
        self: &Arc<Self>,
        hooks: ClearHooks,
        budget: Duration,
    ) -> ClearReport {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let me = self.clone();
        tokio::spawn(async move { me.clear_task(hooks, budget, tx).await });
        rx.await
            .unwrap_or_else(|_| ClearReport::early("unknown", "clear_task_lost"))
    }
    async fn clear_task(
        self: Arc<Self>,
        hooks: ClearHooks,
        budget: Duration,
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
        let mut rep = match self.clear_inner(&hooks, deadline).await {
            Ok(rep) => rep,
            Err(rep) => rep,
        };
        rep.finish();
        let _ = tx.send(rep);
    }

    async fn clear_inner(
        &self,
        hooks: &ClearHooks,
        deadline: Instant,
    ) -> Result<ClearReport, ClearReport> {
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
            match (hooks.local_max)(t) {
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
        let created = info.created.unix_timestamp_nanos().to_string();
        // Existing unresolved marker first: at most one, exact
        // identity, single bounded readback, no automatic re-delete.
        // (target, ack_pending_is_marker): retained count is the
        // start snapshot minus this item only when the snapshot's
        // ack_pending provably belongs to the marker itself
        // (max_ack_pending=1 and marker seq == delivered high
        // water); an absent old marker must not deduct a newer
        // in-flight message.
        let mut marker_cleared: Option<(&str, bool)> = None;
        match (hooks.pending_intents)() {
            None => return Err(refused("local_state_unknown")),
            Some(list) if list.len() > 1 => {
                return Err(refused("clear_intent_conflict"))
            }
            Some(list) if list.len() == 1 => {
                let (target, seq, stream_name, marker_created) = &list[0];
                let idx = if target == "gpt" { 0 } else if target == "muse" { 1 } else { 2 };
                if idx == 2
                    || stream_name != &self.stream_name
                    || marker_created != &created
                {
                    return Err(refused("clear_intent_identity_conflict"));
                }
                let early = |status: &str, reason: &str| {
                    let mut rep = ClearReport {
                        status: status.into(),
                        reason: Some(reason.into()),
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
                    rep.directions[idx].remaining = 1;
                    rep.finish();
                    rep
                };
                match bounded(deadline, stream.get_raw_message(*seq)).await {
                    Some(Err(e))
                        if matches!(e.kind(), RawMessageErrorKind::NoMessageFound) =>
                    {
                        if !(hooks.resolve_intent)(target, *seq, stream_name, marker_created)
                        {
                            return Err(early("unknown", "clear_intent_resolve_failed"));
                        }
                        marker_cleared = Some((
                            if idx == 0 { "gpt" } else { "muse" },
                            *seq == snap[idx].1 && snap[idx].3 > 0,
                        ));
                    }
                    Some(Ok(raw)) => {
                        // F1: this explicit re-confirmation may
                        // re-dispose the exact authorized marker
                        // (identity already verified; subject must
                        // match exactly). Not an automatic retry;
                        // ordinary taken messages are untouched.
                        if raw.subject.as_str() != format!("agent.{target}") {
                            return Err(refused("clear_intent_subject_conflict"));
                        }
                        match bounded(deadline, stream.delete_message(*seq)).await {
                            Some(Ok(true)) => {
                                if !(hooks.resolve_intent)(
                                    target,
                                    *seq,
                                    stream_name,
                                    marker_created,
                                ) {
                                    return Err(early(
                                        "unknown",
                                        "clear_intent_resolve_failed",
                                    ));
                                }
                                marker_cleared = Some((
                                    if idx == 0 { "gpt" } else { "muse" },
                                    *seq == snap[idx].1 && snap[idx].3 > 0,
                                ));
                            }
                            Some(Ok(false)) => {
                                // Second request refused proves only
                                // that request ended; the first
                                // unresolved request may still land.
                                // Marker is retained; a later explicit
                                // confirmation may re-dispose it.
                                return Err(early(
                                    "unknown",
                                    "clear_intent_delete_refused",
                                ));
                            }
                            Some(Err(e))
                                if matches!(
                                    e.kind(),
                                    DeleteMessageErrorKind::JetStream(_)
                                ) =>
                            {
                                // Same as Ok(false): retain marker.
                                return Err(early(
                                    "unknown",
                                    "clear_intent_delete_refused",
                                ));
                            }
                            _ => {
                                return Err(early("unknown", "delete_unresolved"));
                            }
                        }
                    }
                    _ => {
                        return Err(early("unknown", "clear_intent_unproven"));
                    }
                }
            }
            _ => {}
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
                // Persist marker before the request is sent; write
                // failure means zero delete for this item.
                if !(hooks.record_intent)(TARGETS[idx], *seq, &self.stream_name, &created) {
                    failure = Some("clear_intent_write_failed");
                    break 'delete;
                }
                match bounded(deadline, stream.delete_message(*seq)).await {
                    Some(Ok(true)) => {
                        if (hooks.resolve_intent)(
                            TARGETS[idx],
                            *seq,
                            &self.stream_name,
                            &created,
                        ) {
                            rep.directions[idx].cleared += 1;
                        } else {
                            failure = Some("clear_intent_resolve_failed");
                            unresolved = Some(*seq);
                            break 'delete;
                        }
                    }
                    Some(Ok(false)) => {
                        // Broker answered: no late execution; resolve.
                        let _ = (hooks.resolve_intent)(
                            TARGETS[idx],
                            *seq,
                            &self.stream_name,
                            &created,
                        );
                        failure = Some("delete_not_confirmed");
                        break 'delete;
                    }
                    Some(Err(e))
                        if matches!(e.kind(), DeleteMessageErrorKind::JetStream(_)) =>
                    {
                        // Broker answered: operation ended, resolve.
                        let _ = (hooks.resolve_intent)(
                            TARGETS[idx],
                            *seq,
                            &self.stream_name,
                            &created,
                        );
                        failure = Some("delete_failed");
                        break 'delete;
                    }
                    Some(Err(_)) => {
                        // Marker remains; deliver blocks this seq.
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
        // Short bounded readback only; unresolved marker persists
        // beyond this request without holding either fetch gate.
        let deadline = if unresolved.is_some() {
            Instant::now() + Duration::from_secs(2)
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
        if let Some((t, was_taken)) = marker_cleared {
            let d = &mut rep.directions[if t == "gpt" { 0 } else { 1 }];
            d.cleared += 1;
            if was_taken && d.retained_taken > 0 {
                d.retained_taken -= 1;
            }
            rep.finish();
        }
        // Absent proof for unresolved seq resolves its marker.
        if let Some(seq) = unresolved {
            let idx = candidates
                .iter()
                .position(|seqs| seqs.contains(&seq))
                .unwrap_or(0);
            if rep.directions[idx].remaining == 0
                || matches!(
                    bounded(
                        Instant::now() + Duration::from_secs(2),
                        stream.get_raw_message(seq),
                    )
                    .await,
                    Some(Err(e))
                        if matches!(e.kind(), RawMessageErrorKind::NoMessageFound)
                )
            {
                if (hooks.resolve_intent)(TARGETS[idx], seq, &self.stream_name, &created)
                    && matches!(failure, Some("delete_unresolved") | Some("delete_timeout"))
                {
                    failure = Some("delete_timeout_reconciled");
                }
            }
        }
        rep.status = if matches!(
            failure,
            Some("delete_unresolved")
                | Some("delete_timeout")
                | Some("clear_intent_write_failed")
                | Some("clear_intent_resolve_failed")
        ) {
            rep.reason = failure.map(|r| r.into());
            "unknown".into()
        } else if readback_failed {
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
        Ok(rep)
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

    #[tokio::test]
    #[ignore]
    async fn d08_isolated_duplicate_redelivery_batch() {
        // Explicit isolated instance required: never default to
        // the production NATS port, refuse when unspecified.
        let url = std::env::var("BRIDGE_TEST_NATS")
            .expect("BRIDGE_TEST_NATS must name an isolated NATS instance");
        assert!(!url.contains(":14222"),
            "refusing production NATS port in D08 isolated test: {url}");
        let token = std::env::var("BRIDGE_TEST_NATS_TOKEN").ok();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let ch = super::Channel::connect_stream(&url, "AGENT_D08_TEST", token.as_deref())
            .await.expect("connect isolated");
        // Duplicate publish: same id stored once.
        let dup_id = format!("d08-{run}-dup");
        let r1 = ch.publish_with_id("gpt", "d08-a", "muse", &dup_id).await.unwrap();
        let r2 = ch.publish_with_id("gpt", "d08-a", "muse", &dup_id).await.unwrap();
        assert!(!r1.duplicate); assert!(r2.duplicate);
        assert_eq!(r1.sequence, r2.sequence);
        let consumer = ch.consumer("gpt").await.expect("consumer");
        // First fetch without ACK, then redelivery of the SAME
        // sequence with delivered > 1 after ack_wait (2s).
        let (body1, msg1) = {
            let g = ch.try_fetch_guard("gpt").unwrap();
            let got = ch.fetch_next_held("gpt", &consumer, &g).await.unwrap().expect("first");
            drop(g); got
        };
        let (seq1, delivered1) = { let i = msg1.info().unwrap();
            (i.stream_sequence, i.delivered) };
        assert_eq!(seq1, r1.sequence);
        assert_eq!(delivered1, 1);
        assert!(body1.contains("d08-a"), "body1={body1}");
        drop(msg1); // no ACK: must redeliver, not advance
        tokio::time::sleep(std::time::Duration::from_millis(2600)).await;
        let (body2, msg2) = {
            let g = ch.try_fetch_guard("gpt").unwrap();
            let got = ch.fetch_next_held("gpt", &consumer, &g).await.unwrap().expect("redelivery");
            drop(g); got
        };
        let (seq2, delivered2) = { let i = msg2.info().unwrap();
            (i.stream_sequence, i.delivered) };
        assert_eq!(seq2, seq1, "redelivery must be the same sequence");
        assert!(delivered2 > 1, "delivered={delivered2}");
        assert_eq!(body2, body1);
        msg2.ack().await.unwrap();
        // Three backlog messages: fetched in stream order,
        // each ACKed, contents exact and complete.
        let mut seqs = Vec::new();
        for i in 0..3 {
            let r = ch.publish_with_id("gpt", &format!("d08-b{i}"), "muse",
                &format!("d08-{run}-batch-{i}")).await.unwrap();
            assert!(!r.duplicate);
            seqs.push(r.sequence);
        }
        assert!(seqs.windows(2).all(|w| w[0] < w[1]));
        let mut members: Vec<(u64, String)> = Vec::new();
        for i in 0..3 {
            let g = ch.try_fetch_guard("gpt").unwrap();
            let (body, m) = ch.fetch_next_held("gpt", &consumer, &g).await.unwrap()
                .unwrap_or_else(|| panic!("batch message {i} missing"));
            drop(g);
            let mseq = m.info().unwrap().stream_sequence;
            assert_eq!(mseq, seqs[i], "batch order at {i}");
            assert!(body.contains(&format!("d08-b{i}")), "body={body}");
            members.push((mseq, format!("d08-b{i}")));
            m.ack().await.unwrap();
        }
        assert_eq!(members.len(), 3, "all three backlog messages consumed+acked");
        // Queue drained: nothing left to fetch.
        let g = ch.try_fetch_guard("gpt").unwrap();
        assert!(ch.fetch_next_held("gpt", &consumer, &g).await.unwrap().is_none(),
            "queue must be drained after three ACKs");
        drop(g);
    }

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

