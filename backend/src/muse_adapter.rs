use crate::gpt_adapter::SendOutcome;
use std::io::Write;
use std::process::{Command, Stdio};
/// Muse Adapter (0206): reuse validated muse-cli session channel.
/// Identity = configured session id; delivery proof = exact fresh echo
/// of the sent body in CLI output, otherwise Unknown (never resend).
pub struct MuseAdapter {
    pub cli_cmd: String,
    pub session_id: String,
}
impl MuseAdapter {
    pub fn from_env() -> Self {
        Self {
            cli_cmd: std::env::var("BRIDGE_MUSE_CLI_CMD").unwrap_or_default(),
            session_id: std::env::var("BRIDGE_MUSE_CLI_SESSION_ID").unwrap_or_default(),
        }
    }
    pub fn identity_ok(&self) -> bool {
        !self.cli_cmd.is_empty() && self.session_id.len() >= 8
    }
    pub fn send(&self, body: &str) -> SendOutcome {
        if !self.identity_ok() || body.trim().is_empty() {
            return SendOutcome::Failed("identity".into());
        }
        let mut child = match Command::new("sh")
            .arg("-c")
            .arg(&self.cli_cmd)
            .env("BRIDGE_MUSE_CLI_SESSION_ID", &self.session_id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => return SendOutcome::Failed(e.to_string()),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(body.as_bytes());
        }
        match child.wait_with_output() {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                if text.lines().any(|l| l.trim() == body.trim()) {
                    SendOutcome::Delivered("fresh_echo".into())
                } else {
                    SendOutcome::Unknown("no_fresh_echo".into())
                }
            }
            Ok(out) => SendOutcome::Unknown(format!("exit={:?}", out.status.code())),
            Err(e) => SendOutcome::Unknown(e.to_string()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity() {
        assert!(!MuseAdapter {
            cli_cmd: String::new(),
            session_id: String::new()
        }
        .identity_ok());
        assert!(MuseAdapter {
            cli_cmd: "cat".into(),
            session_id: "12345678".into()
        }
        .identity_ok());
    }
    #[test]
    fn echo_delivered() {
        let a = MuseAdapter {
            cli_cmd: "cat".into(),
            session_id: "12345678".into(),
        };
        assert_eq!(a.send("hello"), SendOutcome::Delivered("fresh_echo".into()));
    }
    #[test]
    fn no_echo_unknown() {
        let a = MuseAdapter {
            cli_cmd: "true".into(),
            session_id: "12345678".into(),
        };
        assert!(matches!(a.send("hello"), SendOutcome::Unknown(_)));
    }
}
