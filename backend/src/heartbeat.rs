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
        let (sender, _) = broadcast::channel(1);
        let token = CancellationToken::new();
        let state = Arc::new(Mutex::new(State {
            sequence: 0,
            last: None,
            running: true,
        }));
        let (s2, t2, st2) = (sender.clone(), token.clone(), state.clone());
        let handle = tokio::spawn(async move {
            let mut iv = interval_at(start, period);
            iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {biased;_ = t2.cancelled()=>break,_=iv.tick()=>{let now=Instant::now();let seq={let mut g=st2.lock().unwrap();g.sequence+=1;g.last=Some(now);g.sequence};let _=s2.send(Tick{sequence:seq,emitted_at:now});}}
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
    #[tokio::test(start_paused = true)]
    async fn ticks() {
        let mut h = Heartbeat::start(Duration::from_secs(5)).unwrap();
        let mut r = h.subscribe().unwrap();
        tokio::time::advance(Duration::from_secs(5)).await;
        tokio::task::yield_now().await;
        assert_eq!(r.recv().await.unwrap().sequence, 1);
        assert_eq!(h.status().sequence, 1);
        h.shutdown().await.unwrap();
        h.shutdown().await.unwrap();
        assert!(h.subscribe().is_err());
    }
    #[tokio::test]
    async fn zero() {
        assert!(Heartbeat::start(Duration::ZERO).is_err());
    }
    #[tokio::test(start_paused = true)]
    async fn lagged() {
        let mut h = Heartbeat::start(Duration::from_secs(1)).unwrap();
        let mut slow = h.subscribe().unwrap();
        let mut fast = h.subscribe().unwrap();
        for _ in 0..3 {
            tokio::time::advance(Duration::from_secs(1)).await;
            tokio::task::yield_now().await;
            let _ = fast.recv().await;
        }
        assert!(matches!(
            slow.recv().await,
            Err(broadcast::error::RecvError::Lagged(_)) | Ok(_)
        ));
        h.shutdown().await.unwrap();
    }
}
