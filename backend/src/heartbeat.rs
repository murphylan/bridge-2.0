use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::{interval_at, Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
#[derive(Debug, Clone, Copy)]
pub struct Tick {
    pub sequence: u64,
    pub emitted_at: Instant,
}
#[derive(Debug, Clone, Copy)]
pub struct HeartbeatStatus {
    pub running: bool,
    pub sequence: u64,
    pub last_tick_at: Option<Instant>,
}
#[derive(Debug, thiserror::Error)]
pub enum HeartbeatError {
    #[error("invalid period")]
    InvalidPeriod,
    #[error("stopped")]
    Stopped,
    #[error("Tokio runtime required")]
    NoRuntime,
    #[error("join: {0}")]
    Join(#[from] tokio::task::JoinError),
}
struct State {
    sequence: u64,
    last: Option<Instant>,
    running: bool,
}
pub struct Heartbeat {
    sender: Option<broadcast::Sender<Tick>>,
    token: CancellationToken,
    handle: Option<JoinHandle<()>>,
    state: Arc<Mutex<State>>,
}
impl Heartbeat {
    pub fn start(period: Duration) -> Result<Self, HeartbeatError> {
        if period.is_zero() {
            return Err(HeartbeatError::InvalidPeriod);
        }
        let start = Instant::now()
            .checked_add(period)
            .ok_or(HeartbeatError::InvalidPeriod)?;
        let runtime =
            tokio::runtime::Handle::try_current().map_err(|_| HeartbeatError::NoRuntime)?;
        let (sender, _) = broadcast::channel(1);
        let token = CancellationToken::new();
        let state = Arc::new(Mutex::new(State {
            sequence: 0,
            last: None,
            running: true,
        }));
        let (s2, t2, st2) = (sender.clone(), token.clone(), state.clone());
        let handle = runtime.spawn(async move {
            let mut iv = interval_at(start, period);
            iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = t2.cancelled() => break,
                    _ = iv.tick() => {
                        let now = Instant::now();
                        let sequence = {
                            let mut state = st2.lock().unwrap();
                            state.sequence += 1;
                            state.last = Some(now);
                            state.sequence
                        };
                        let _ = s2.send(Tick { sequence, emitted_at: now });
                    }
                }
            }
            st2.lock().unwrap().running = false;
        });
        Ok(Self {
            sender: Some(sender),
            token,
            handle: Some(handle),
            state,
        })
    }
    pub fn subscribe(&self) -> Result<broadcast::Receiver<Tick>, HeartbeatError> {
        if !self.status().running {
            return Err(HeartbeatError::Stopped);
        }
        self.sender
            .as_ref()
            .map(|s| s.subscribe())
            .ok_or(HeartbeatError::Stopped)
    }
    pub fn status(&self) -> HeartbeatStatus {
        let g = self.state.lock().unwrap();
        let running = g.running
            && self
                .handle
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false);
        HeartbeatStatus {
            running,
            sequence: g.sequence,
            last_tick_at: g.last,
        }
    }
    pub async fn shutdown(&mut self) -> Result<(), HeartbeatError> {
        self.token.cancel();
        self.sender.take();
        if let Some(h) = self.handle.take() {
            h.await?;
        }
        self.state.lock().unwrap().running = false;
        Ok(())
    }
}
impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.token.cancel();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::broadcast::error::{RecvError, TryRecvError};

    #[tokio::test(start_paused = true)]
    async fn ticks_and_shutdown() {
        let mut h = Heartbeat::start(Duration::from_secs(5)).unwrap();
        let mut r = h.subscribe().unwrap();
        let initial = h.status();
        assert!(initial.running);
        assert_eq!(initial.sequence, 0);
        assert!(initial.last_tick_at.is_none());
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(4)).await;
        tokio::task::yield_now().await;
        assert!(matches!(r.try_recv(), Err(TryRecvError::Empty)));
        tokio::time::advance(Duration::from_secs(1)).await;
        let first = r.recv().await.unwrap();
        assert_eq!(first.sequence, 1);
        assert_eq!(h.status().last_tick_at, Some(first.emitted_at));
        assert_eq!(h.status().sequence, 1);
        h.shutdown().await.unwrap();
        h.shutdown().await.unwrap();
        assert!(!h.status().running);
        assert!(h.subscribe().is_err());
        assert!(matches!(r.recv().await, Err(RecvError::Closed)));
        tokio::time::advance(Duration::from_secs(30)).await;
        assert_eq!(h.status().sequence, 1);
        let h = Heartbeat::start(Duration::from_secs(5)).unwrap();
        let mut r = h.subscribe().unwrap();
        drop(h);
        assert!(matches!(r.recv().await, Err(RecvError::Closed)));
    }

    #[tokio::test]
    async fn invalid_periods() {
        assert!(matches!(
            Heartbeat::start(Duration::ZERO),
            Err(HeartbeatError::InvalidPeriod)
        ));
        assert!(matches!(
            Heartbeat::start(Duration::MAX),
            Err(HeartbeatError::InvalidPeriod)
        ));
    }

    #[test]
    fn missing_runtime_returns_error() {
        assert!(matches!(
            Heartbeat::start(Duration::from_secs(1)),
            Err(HeartbeatError::NoRuntime)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn lagged_receiver_does_not_block_fast_receiver() {
        let mut h = Heartbeat::start(Duration::from_secs(1)).unwrap();
        let mut slow = h.subscribe().unwrap();
        let mut fast = h.subscribe().unwrap();
        tokio::task::yield_now().await;
        for seq in 1..=3 {
            tokio::time::advance(Duration::from_secs(1)).await;
            assert_eq!(fast.recv().await.unwrap().sequence, seq);
        }
        assert!(matches!(slow.recv().await, Err(RecvError::Lagged(2))));
        assert_eq!(slow.recv().await.unwrap().sequence, 3);
        drop(slow);
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(fast.recv().await.unwrap().sequence, 4);
        assert_eq!(h.status().sequence, 4);
        h.shutdown().await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn missed_ticks_are_not_replayed() {
        let mut h = Heartbeat::start(Duration::from_secs(1)).unwrap();
        let mut r = h.subscribe().unwrap();
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(10)).await;
        let first = r.recv().await.unwrap();
        assert_eq!(first.sequence, 1);
        tokio::task::yield_now().await;
        assert_eq!(h.status().sequence, 1);
        assert!(matches!(r.try_recv(), Err(TryRecvError::Empty)));
        tokio::time::advance(Duration::from_secs(1)).await;
        let second = r.recv().await.unwrap();
        assert_eq!(second.sequence, 2);
        assert!(second.emitted_at >= first.emitted_at + Duration::from_secs(1));
        h.shutdown().await.unwrap();
    }
}
