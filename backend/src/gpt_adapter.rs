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
    #[error("worker failed code={0} out={1}")]
    WorkerFailed(i32, String),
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

// Real AX integration: reuses the proven native workers (bridge-ax for
// session read, bridge-gpt-send for guarded send + echo) via stdin/stdout
// JSON, same protocol as the 1.0 PM. Identity = bundle id + non-empty
// session rows; send requires Idle, empty draft (enforced by sender),
// receipt sent+echo_confirmed, then fresh_echo re-read confirmation.
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
#[derive(Debug, Clone)]
pub struct GptAdapter {
    pub ax_bin: PathBuf,
    pub sender_bin: PathBuf,
    pub bundle_id: String,
}
fn run_worker(bin: &PathBuf, bundle: &str, input: &str) -> Result<String, AdapterError> {
    let mut child = Command::new(bin)
        .env("BRIDGE_GPT_BUNDLE_ID", bundle).env("PM_PAUSE_FILE", std::env::var("PM_PAUSE_FILE").unwrap_or_default()).env("PM_PAUSE_FILE", std::env::var("PM_PAUSE_FILE").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| AdapterError::Unknown)?;
    child.stdin.take().ok_or(AdapterError::Unknown)?.write_all(input.as_bytes()).map_err(|_| AdapterError::Unknown)?;
    let out = child.wait_with_output().map_err(|_| AdapterError::Unknown)?;
    let text = String::from_utf8(out.stdout).map_err(|_| AdapterError::Unknown)?;
    if !out.status.success() { return Err(AdapterError::WorkerFailed(out.status.code().unwrap_or(-1), text)); }
    Ok(text)
}
impl GptAdapter {
    pub fn from_env() -> Self {
        let dir = std::env::var("BRIDGE_AX_BIN_DIR").unwrap_or_default();
        Self {
            ax_bin: PathBuf::from(&dir).join("bridge-ax"),
            sender_bin: PathBuf::from(&dir).join("bridge-gpt-send"),
            bundle_id: std::env::var("BRIDGE_GPT_BUNDLE_ID").unwrap_or_else(|_| "com.openai.codex".into()),
        }
    }
    pub fn read_session(&self) -> Result<Vec<Turn>, AdapterError> {
        if self.bundle_id.split('.').count() < 2 { return Err(AdapterError::Unknown); }
        let raw = run_worker(&self.ax_bin, &self.bundle_id, "{}")?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(&raw).map_err(|_| AdapterError::Unknown)?;
        if rows.is_empty() { return Err(AdapterError::Unknown); }
        Ok(rows.iter().map(|r| Turn {
            role: r["role"].as_str().unwrap_or_default().into(),
            text: r["text"].as_str().unwrap_or_default().into(),
        }).collect())
    }
    pub fn send(&self, body: &str) -> Result<bool, AdapterError> {
        let before = self.read_session()?;
        // Unknown-delivery guard: never resend a body already in recent
        // user turns; a prior unknown may already have delivered.
        if recent_turns(&before).iter().any(|t| t.role == "user" && t.text.contains(body)) { return Err(AdapterError::Unknown); }
        // Native sender enforces session identity, busy, single editor,
        // empty draft, same/current window and exact draft readback
        // before press (bridge-gpt-send scan checks); do not duplicate.
        let req = serde_json::json!({"send": body, "before": before.iter().map(|t| serde_json::json!({"role": t.role, "text": t.text})).collect::<Vec<_>>()});
        let raw = match run_worker(&self.sender_bin, &self.bundle_id, &req.to_string()) {
            Ok(r) => r,
            Err(e) => {
                // Postwrite failures (e.g. echo_missing) may still have
                // delivered; reconcile by re-reading, never resend.
                if let Ok(after) = self.read_session() {
                    if confirm_delivery(&before, &after, body) { return Ok(true); }
                }
                return Err(e);
            }
        };
        let receipt: serde_json::Value = serde_json::from_str(&raw).map_err(|_| AdapterError::Unknown)?;
        if receipt["sent"].as_bool() != Some(true) || receipt["echo_confirmed"].as_bool() != Some(true) {
            return Err(AdapterError::Unknown);
        }
        let after = self.read_session()?;
        Ok(confirm_delivery(&before, &after, body) || receipt["ledger_fresh_echo"].as_bool() == Some(true))
    }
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
