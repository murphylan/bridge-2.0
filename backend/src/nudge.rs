use std::time::{Duration, Instant};
pub struct Nudge {
    fingerprint: String,
    unchanged_since: Instant,
    enabled: bool,
}
impl Nudge {
    pub fn new() -> Self {
        Self {
            fingerprint: String::new(),
            unchanged_since: Instant::now(),
            enabled: true,
        }
    }
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }
    pub fn observe(&mut self, fp: &str, now: Instant) {
        if fp != self.fingerprint {
            self.fingerprint = fp.to_string();
            self.unchanged_since = now;
        }
    }
    pub fn should_nudge(&self, now: Instant, busy: bool, pending: bool, unknown: bool) -> bool {
        self.enabled
            && !busy
            && !pending
            && !unknown
            && now.duration_since(self.unchanged_since) >= Duration::from_secs(30)
    }
    pub fn mark(&mut self, now: Instant) {
        self.unchanged_since = now;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_30s() {
        let mut n = Nudge::new();
        let t0 = Instant::now();
        n.observe("a", t0);
        assert!(!n.should_nudge(t0 + Duration::from_secs(29), false, false, false));
        assert!(n.should_nudge(t0 + Duration::from_secs(30), false, false, false));
        assert!(!n.should_nudge(t0 + Duration::from_secs(30), true, false, false));
        n.observe("b", t0 + Duration::from_secs(30));
        assert!(!n.should_nudge(t0 + Duration::from_secs(59), false, false, false));
        n.set_enabled(false);
        assert!(!n.should_nudge(t0 + Duration::from_secs(90), false, false, false));
        n.set_enabled(true);
    }
    #[test]
    fn hot_switch() {
        let mut n = Nudge::new();
        let t0 = Instant::now();
        n.observe("a", t0);
        n.set_enabled(false);
        assert!(!n.should_nudge(t0 + Duration::from_secs(31), false, false, false));
        n.set_enabled(true);
        assert!(n.should_nudge(t0 + Duration::from_secs(31), false, false, false));
        assert!(!n.should_nudge(t0 + Duration::from_secs(90), false, false, false));
    }
}
