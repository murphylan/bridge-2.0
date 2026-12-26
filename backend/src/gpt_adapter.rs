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
    // Strong proof only: exact-body user-turn count increases and the
    // new exact turn appears after the before snapshot. Historical or
    // merely-containing messages never prove this delivery.
    let count = |ts: &[Turn]| {
        ts.iter()
            .filter(|t| t.role == "user" && t.text.trim() == body.trim())
            .count()
    };
    count(after) > count(before)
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
/// Bounded subprocess (D05): on timeout the whole process group
/// is killed and reaped, never just the waiting future.
fn run_worker(
    bin: &PathBuf,
    bundle: &str,
    input: &str,
    timeout_secs: u64,
) -> Result<String, AdapterError> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let mut child = Command::new(bin)
        .env("BRIDGE_GPT_BUNDLE_ID", bundle)
        .env(
            "PM_PAUSE_FILE",
            std::env::var("PM_PAUSE_FILE").unwrap_or_default(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| AdapterError::Unknown)?;
    let pid = child.id();
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let mut stdout = child.stdout.take().ok_or(AdapterError::Unknown)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        let _ = tx.send(buf);
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = Command::new("kill")
                    .args(["-KILL", &format!("-{pid}")])
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                return Err(AdapterError::Unknown);
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => {
                let _ = Command::new("kill")
                    .args(["-KILL", &format!("-{pid}")])
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                return Err(AdapterError::Unknown);
            }
        }
    };
    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
    let text = rx
        .recv_timeout(remaining.max(std::time::Duration::from_millis(100)))
        .map_err(|_| AdapterError::Unknown)?;
    if !status.success() {
        return Err(AdapterError::WorkerFailed(
            status.code().unwrap_or(-1),
            text,
        ));
    }
    Ok(text)
}
#[derive(Debug, PartialEq)]
pub enum SendOutcome {
    Delivered(String),
    Unknown(String),
    Failed(String),
}
pub fn classify(echo: bool, strong: bool, reread: bool, proof: String) -> SendOutcome {
    if echo && (strong || reread) {
        SendOutcome::Delivered(proof)
    } else if echo {
        SendOutcome::Unknown(proof)
    } else {
        SendOutcome::Unknown("no_echo".into())
    }
}
impl GptAdapter {
    pub fn from_env() -> Self {
        let dir = std::env::var("BRIDGE_AX_BIN_DIR").unwrap_or_default();
        Self {
            ax_bin: PathBuf::from(&dir).join("bridge-ax"),
            sender_bin: PathBuf::from(&dir).join("bridge-gpt-send"),
            bundle_id: std::env::var("BRIDGE_GPT_BUNDLE_ID")
                .unwrap_or_else(|_| "com.openai.codex".into()),
        }
    }
    pub fn read_session(&self) -> Result<Vec<Turn>, AdapterError> {
        if self.bundle_id.split('.').count() < 2 {
            return Err(AdapterError::Unknown);
        }
        let raw = run_worker(&self.ax_bin, &self.bundle_id, "{}", 5)?;
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&raw).map_err(|_| AdapterError::Unknown)?;
        if rows.is_empty() {
            return Err(AdapterError::Unknown);
        }
        Ok(rows
            .iter()
            .map(|r| Turn {
                role: r["role"].as_str().unwrap_or_default().into(),
                text: r["text"].as_str().unwrap_or_default().into(),
            })
            .collect())
    }
    /// before is the persisted intent snapshot from Runtime; a
    /// historical same body neither blocks a legal new send nor
    /// proves delivery (confirm_delivery counts the increase).
    pub fn send(&self, body: &str, before: &[Turn]) -> SendOutcome {
        let req = serde_json::json!({"send": body, "before": before.iter().map(|t| serde_json::json!({"role": t.role, "text": t.text})).collect::<Vec<_>>()});
        match run_worker(&self.sender_bin, &self.bundle_id, &req.to_string(), 22) {
            Ok(raw) => {
                let receipt: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
                let proof = receipt["ledger_echo_proof"]
                    .as_str()
                    .unwrap_or("none")
                    .to_string();
                let strong = receipt["ledger_fresh_echo"].as_bool() == Some(true);
                let reread = self
                    .read_session()
                    .map(|a| confirm_delivery(before, &a, body))
                    .unwrap_or(false);
                classify(
                    receipt["sent"].as_bool() == Some(true)
                        && receipt["echo_confirmed"].as_bool() == Some(true),
                    strong,
                    reread,
                    proof,
                )
            }
            Err(AdapterError::WorkerFailed(code, _))
                if matches!(code, 12 | 17 | 30 | 31 | 32 | 33 | 34) =>
            {
                SendOutcome::Failed(format!("prewrite_code={code}"))
            }
            Err(e) => {
                if self
                    .read_session()
                    .map(|a| confirm_delivery(before, &a, body))
                    .unwrap_or(false)
                {
                    SendOutcome::Delivered("reread".into())
                } else {
                    SendOutcome::Unknown(e.to_string())
                }
            }
        }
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
    fn tri_state() {
        assert_eq!(
            classify(true, true, false, "full_history".into()),
            SendOutcome::Delivered("full_history".into())
        );
        assert_eq!(
            classify(true, false, false, "weak_native".into()),
            SendOutcome::Unknown("weak_native".into())
        );
        assert_eq!(
            classify(true, false, true, "weak_native".into()),
            SendOutcome::Delivered("weak_native".into())
        );
    }
    #[test]
    fn historical_same_body_not_delivered() {
        let t = vec![Turn {
            role: "user".into(),
            text: "same".into(),
        }];
        assert!(!confirm_delivery(&t, &t, "same"));
    }
    #[test]
    fn containing_not_delivered() {
        let b = vec![];
        let a = vec![Turn {
            role: "user".into(),
            text: "prefix hi suffix".into(),
        }];
        assert!(!confirm_delivery(&b, &a, "hi"));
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
