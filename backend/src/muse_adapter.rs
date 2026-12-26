use crate::gpt_adapter::{confirm_delivery, SendOutcome, Turn};
use std::process::Command;
/// Muse Adapter (0206): proven muse-cli protocol
///   <cli> status  --thread <session>
///   <cli> history --thread <session> --limit 50
///   <cli> send    --thread <session> --wait 15 [--] <body>
/// Delivered only when target-session history gains the exact body;
/// CLI stdout echo is never delivery evidence. Unknown never resends.
pub struct MuseAdapter {
    pub cli: Vec<String>,
    pub session_id: String,
}
impl MuseAdapter {
    pub fn from_env() -> Self {
        Self {
            cli: std::env::var("BRIDGE_MUSE_CLI_CMD")
                .unwrap_or_default()
                .split_whitespace()
                .map(String::from)
                .collect(),
            session_id: std::env::var("BRIDGE_MUSE_CLI_SESSION_ID").unwrap_or_default(),
        }
    }
    fn run(&self, op: &str, extra: &[&str]) -> Result<String, String> {
        if self.cli.is_empty() || self.session_id.trim().is_empty() {
            return Err("identity".into());
        }
        let out = Command::new(&self.cli[0])
            .args(&self.cli[1..])
            .args([op, "--thread", &self.session_id])
            .args(extra)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("exit={:?}", out.status.code()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
    pub fn status_ok(&self) -> bool {
        if self.cli.is_empty() || self.session_id.trim().is_empty() {
            return false;
        }
        let run = |op: &str| {
            Command::new(&self.cli[0])
                .args(&self.cli[1..])
                .arg(op)
                .output()
        };
        let Ok(out) = run("status") else { return false };
        if !out.status.success() {
            return false;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
            return false;
        };
        if v["sessions"].as_u64().unwrap_or(0) < 1 {
            return false;
        }
        let Ok(threads) = run("threads") else {
            return false;
        };
        if !threads.status.success() {
            return false;
        }
        let Ok(list) = serde_json::from_slice::<Vec<serde_json::Value>>(&threads.stdout) else {
            return false;
        };
        list.iter()
            .any(|t| t["session_id"].as_str() == Some(self.session_id.as_str()))
    }
    pub fn history(&self) -> Result<Vec<Turn>, String> {
        let raw = self.run("history", &["--limit", "50"])?;
        parse_history(&raw)
    }
    pub fn send(&self, body: &str) -> SendOutcome {
        if body.trim().is_empty() || !self.status_ok() {
            return SendOutcome::Failed("identity".into());
        }
        let before = match self.history() {
            Ok(h) => h,
            Err(e) => return SendOutcome::Failed(e),
        };
        let mut extra = vec!["--wait", "15"];
        if body.starts_with('-') {
            extra.push("--");
        }
        extra.push(body);
        match self.run("send", &extra) {
            Ok(_) => match self.history() {
                Ok(after) if confirm_delivery(&before, &after, body) => {
                    SendOutcome::Delivered("history_fresh_echo".into())
                }
                _ => SendOutcome::Unknown("no_history_echo".into()),
            },
            Err(e) => SendOutcome::Unknown(e),
        }
    }
}
pub fn parse_history(raw: &str) -> Result<Vec<Turn>, String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let list = v
        .as_array()
        .cloned()
        .or_else(|| {
            ["messages", "entries", "history", "items"]
                .iter()
                .find_map(|k| v[*k].as_array().cloned())
        })
        .ok_or("history_shape")?;
    Ok(list
        .iter()
        .map(|m| Turn {
            role: m["role"].as_str().unwrap_or_default().into(),
            text: m["text"]
                .as_str()
                .or_else(|| m["content"].as_str())
                .unwrap_or_default()
                .into(),
        })
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse() {
        let h = parse_history(r#"[{"role":"user","text":"hi"}]"#).unwrap();
        assert_eq!(h.len(), 1);
        assert!(parse_history("not json").is_err());
    }
    #[test]
    fn identity_failed() {
        let a = MuseAdapter {
            cli: vec![],
            session_id: String::new(),
        };
        assert!(matches!(a.send("hi"), SendOutcome::Failed(_)));
    }
}
