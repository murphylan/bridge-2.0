//! GPT Agent Adapter (0205): AX read/send contract per DESIGN-BASELINE ch.7.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub role: String,
    pub text: String,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AdapterState {
    Idle,
    Busy,
    Unknown,
}
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum AdapterError {
    #[error("busy")]
    Busy,
    #[error("draft not empty")]
    DraftNotEmpty,
    #[error("readback mismatch")]
    ReadbackMismatch,
    #[error("unknown delivery")]
    Unknown,
}
pub fn parse_frames(text: &str, target: &str) -> Vec<String> {
    let begin = format!("BRIDGE-BEGIN-{target}");
    let end = format!("BRIDGE-END-{target}");
    let mut out = vec![];
    let mut cur: Option<Vec<&str>> = None;
    for line in text.lines() {
        let l = line.trim().trim_end_matches('\\');
        if l == begin {
            cur = Some(vec![])
        } else if l == end {
            if let Some(c) = cur.take() {
                out.push(c.join("\n"))
            }
        } else if let Some(c) = &mut cur {
            c.push(line)
        }
    }
    out
}
pub fn recent_turns(turns: &[Turn]) -> &[Turn] {
    let n = turns.len().saturating_sub(5);
    &turns[n..]
}
pub fn check_send(
    state: AdapterState,
    draft: &str,
    readback: &str,
    body: &str,
) -> Result<(), AdapterError> {
    if state != AdapterState::Idle {
        return Err(AdapterError::Busy);
    }
    if !draft.trim().is_empty() {
        return Err(AdapterError::DraftNotEmpty);
    }
    if readback != body {
        return Err(AdapterError::ReadbackMismatch);
    }
    Ok(())
}
pub fn confirm_delivery(before: &[Turn], after: &[Turn], body: &str) -> bool {
    after.last() != before.last()
        && after
            .last()
            .map(|t| t.role == "user" && t.text.contains(body))
            .unwrap_or(false)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames() {
        assert_eq!(
            parse_frames("BRIDGE-BEGIN-MUSE\nhi\nBRIDGE-END-MUSE", "MUSE"),
            vec!["hi"]
        );
        assert!(parse_frames("BRIDGE-BEGIN-GPT\nhi\nBRIDGE-END-GPT", "MUSE").is_empty());
    }
    #[test]
    fn send_checks() {
        assert_eq!(
            check_send(AdapterState::Busy, "", "x", "x"),
            Err(AdapterError::Busy)
        );
        assert!(check_send(AdapterState::Idle, "", "x", "x").is_ok());
    }
    #[test]
    fn echo() {
        let b = vec![];
        let a = vec![Turn {
            role: "user".into(),
            text: "hi".into(),
        }];
        assert!(confirm_delivery(&b, &a, "hi"));
        assert!(!confirm_delivery(&a, &a, "hi"));
    }
}
