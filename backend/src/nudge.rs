use std::time::{Duration, Instant};
pub struct Nudge {
    last_activity: Instant,
    last_nudge: Option<Instant>,
    count: u32,
}
impl Nudge {
    pub fn new() -> Self {
        Self {
            last_activity: Instant::now(),
            last_nudge: None,
            count: 0,
        }
    }
    pub fn activity(&mut self) {
        self.last_activity = Instant::now();
        self.count = 0;
    }
    pub fn should_nudge(&self, now: Instant, busy: bool) -> bool {
        !busy
            && self.count < 10
            && now.duration_since(self.last_activity) >= Duration::from_secs(30)
            && self
                .last_nudge
                .map(|t| now.duration_since(t) >= Duration::from_secs(30))
                .unwrap_or(true)
    }
    pub fn mark(&mut self, now: Instant) {
        self.last_nudge = Some(now);
        self.count += 1;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_nudges_busy_not() {
        let mut n = Nudge::new();
        let t = n.last_activity + Duration::from_secs(31);
        assert!(n.should_nudge(t, false));
        assert!(!n.should_nudge(t, true));
        n.mark(t);
        assert!(!n.should_nudge(t + Duration::from_secs(10), false));
        n.activity();
        assert_eq!(n.count, 0);
    }
}
