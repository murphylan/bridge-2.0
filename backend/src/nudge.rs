//! Nudge eligibility (0212): pure decision over the shared Patrol
//! snapshot. No count cap; normal communication has priority.
pub fn should_nudge(
    enabled: bool,
    valid: bool,
    fresh: bool,
    now_ms: u64,
    last_changed_at_ms: u64,
    pending: bool,
    unknown: bool,
    idle: bool,
) -> bool {
    enabled
        && valid
        && fresh
        && idle
        && !pending
        && !unknown
        && now_ms.saturating_sub(last_changed_at_ms) >= 30_000
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_30s_and_gates() {
        assert!(!should_nudge(
            true, true, true, 59_999, 30_000, false, false, true
        ));
        assert!(should_nudge(true, true, true, 60_000, 30_000, false, false, true));
        assert!(!should_nudge(true, true, true, 60_000, 30_000, false, false, false));
        assert!(!should_nudge(
            false, true, true, 60_000, 30_000, false, false, true
        ));
        assert!(!should_nudge(
            true, false, true, 60_000, 30_000, false, false, true
        ));
        assert!(!should_nudge(
            true, true, false, 60_000, 30_000, false, false, true
        ));
        assert!(!should_nudge(true, true, true, 60_000, 30_000, true, false, true));
        assert!(!should_nudge(true, true, true, 60_000, 30_000, false, true, true));
    }
}
