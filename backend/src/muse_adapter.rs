use crate::gpt_adapter::{confirm_delivery, AdapterState, SendOutcome, Turn};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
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
        let secs = if op == "send" { 22 } else { 5 };
        self.run_bounded(op, extra, secs)
    }
    /// Bounded subprocess (D05): timeout kills and reaps the
    /// whole process group.
    fn run_bounded(&self, op: &str, extra: &[&str], timeout_secs: u64) -> Result<String, String> {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        if self.cli.is_empty() || self.session_id.trim().is_empty() {
            return Err("identity".into());
        }
        let mut child = Command::new(&self.cli[0])
            .args(&self.cli[1..])
            .args([op, "--thread", &self.session_id])
            .args(extra)
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| e.to_string())?;
        let pid = child.id();
        let mut stdout = child.stdout.take().ok_or("stdout")?;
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
                    return Err("timeout".into());
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(e) => return Err(e.to_string()),
            }
        };
        if !status.success() {
            return Err(format!("exit={:?}", status.code()));
        }
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| "stdout_timeout".to_string())
    }
    pub fn status_ok(&self) -> bool {
        if self.cli.is_empty() || self.session_id.trim().is_empty() {
            return false;
        }
        // status+threads share one 5s absolute budget; stdout is
        // drained concurrently so a full pipe cannot block exit.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let run = |op: &str| {
            use std::io::Read;
            let mut child = Command::new(&self.cli[0])
                .args(&self.cli[1..])
                .arg(op)
                .stdout(Stdio::piped())
                .process_group(0)
                .spawn()?;
            let mut stdout = child.stdout.take().expect("stdout");
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = stdout.read_to_end(&mut buf);
                let _ = tx.send(buf);
            });
            let status = loop {
                match child.try_wait()? {
                    Some(s) => break s,
                    None if std::time::Instant::now() >= deadline => {
                        let _ = Command::new("kill")
                            .args(["-KILL", &format!("-{}", child.id())])
                            .status();
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "status_timeout",
                        ));
                    }
                    None => std::thread::sleep(std::time::Duration::from_millis(50)),
                }
            };
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let out = rx
                .recv_timeout(remaining.max(std::time::Duration::from_millis(100)))
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "stdout"))?;
            Ok(std::process::Output {
                status,
                stdout: out,
                stderr: vec![],
            })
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
    /// Finite watch snapshot (PM-NUDGE-WATCH-DECISION): bounded
    /// sampling, no resident subscription. Watch has its OWN
    /// fixed timeout, independent of history: history elapsed
    /// time is never deducted from it (no shared cycle budget).
    /// The CLI window stays 3s; the process bound is the same
    /// 5s every non-send op already uses, leaving connect and
    /// stdout headroom. Any failure or conflict maps to
    /// Unknown; never affects history/send.
    pub fn watch_state(&self) -> AdapterState {
        match self.run_bounded(
            "watch",
            &["--all", "--timeout", "3", "--n", "4"],
            WATCH_TIMEOUT_SECS,
        ) {
            Ok(raw) => parse_watch_state(&raw),
            Err(_) => AdapterState::Unknown,
        }
    }
    pub fn history(&self) -> Result<Vec<Turn>, String> {
        self.history_bounded(5)
    }
    fn history_bounded(&self, secs: u64) -> Result<Vec<Turn>, String> {
        let raw = self.run_bounded("history", &["--limit", "50"], secs)?;
        parse_history(&raw)
    }
    pub fn send(&self, body: &str, before: &[Turn]) -> SendOutcome {
        // Absolute 30s budget starts before status checks.
        let started = std::time::Instant::now();
        if body.trim().is_empty() {
            return SendOutcome::Failed("identity".into());
        }
        // status+threads is a transient CLI probe, not identity
        // proof: under backlog load it intermittently exceeds its
        // budget and seq head looped Failed identity. Retry once;
        // explicit --thread on send remains the identity binding.
        if !self.status_ok() && !self.status_ok() {
            return SendOutcome::Failed("identity".into());
        }
        let mut extra = vec!["--wait", "15"];
        if body.starts_with('-') {
            extra.push("--");
        }
        extra.push(body);
        match self.run("send", &extra) {
            Ok(_) => match self
                .history_bounded(30u64.saturating_sub(started.elapsed().as_secs()).max(1))
            {
                Ok(after) if confirm_delivery(before, &after, body) => {
                    SendOutcome::Delivered("history_fresh_echo".into())
                }
                _ => SendOutcome::Unknown("no_history_echo".into()),
            },
            Err(e) => SendOutcome::Unknown(e),
        }
    }
}
/// Watch's own process timeout (seconds), independent of the
/// history read in the same patrol cycle. Must exceed the CLI
/// --timeout 3 window so connect/stdout fit inside it; equals
/// the existing 5s bound for non-send ops.
pub const WATCH_TIMEOUT_SECS: u64 = 5;

/// running -> Busy; completed + agent online -> Idle;
/// anything else, missing or conflicting -> Unknown.
pub fn parse_watch_state(raw: &str) -> AdapterState {
    let mut task: Option<String> = None;
    let mut agent_online = false;
    let mut agent_other = false;
    let mut conflict = false;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            return AdapterState::Unknown;
        };
        match v["event"].as_str() {
            Some("task.status") => {
                let s = v["status"].as_str().unwrap_or_default().to_string();
                if task.as_deref().is_some_and(|t| t != s) {
                    conflict = true;
                }
                task = Some(s);
            }
            Some("agent.status") => {
                if v["activity_text"].as_str() == Some("online") {
                    agent_online = true;
                } else {
                    agent_other = true;
                }
            }
            _ => {}
        }
    }
    if conflict || (agent_online && agent_other) {
        return AdapterState::Unknown;
    }
    match task.as_deref() {
        Some("running") => AdapterState::Busy,
        Some("completed") if agent_online => AdapterState::Idle,
        _ => AdapterState::Unknown,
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
    fn watch_state_mapping() {
        let busy = "{\"event\":\"task.status\",\"status\":\"running\"}";
        assert_eq!(parse_watch_state(busy), AdapterState::Busy);
        let idle = "{\"event\":\"agent.status\",\"activity_text\":\"online\"}\n{\"event\":\"task.status\",\"status\":\"completed\"}";
        assert_eq!(parse_watch_state(idle), AdapterState::Idle);
        assert_eq!(parse_watch_state(""), AdapterState::Unknown);
        assert_eq!(
            parse_watch_state("{\"event\":\"task.status\",\"status\":\"failed\"}"),
            AdapterState::Unknown
        );
        let conflict = "{\"event\":\"task.status\",\"status\":\"running\"}\n{\"event\":\"task.status\",\"status\":\"completed\"}";
        assert_eq!(parse_watch_state(conflict), AdapterState::Unknown);
        let no_agent = "{\"event\":\"task.status\",\"status\":\"completed\"}";
        assert_eq!(parse_watch_state(no_agent), AdapterState::Unknown);
        assert_eq!(parse_watch_state("not json"), AdapterState::Unknown);
        let agent_conflict = "{\"event\":\"agent.status\",\"activity_text\":\"online\"}\n{\"event\":\"agent.status\",\"activity_text\":\"Waiting\"}\n{\"event\":\"task.status\",\"status\":\"completed\"}";
        assert_eq!(parse_watch_state(agent_conflict), AdapterState::Unknown);
    }
    #[test]
    fn watch_own_timeout_not_shared_with_history() {
        // Own fixed bound, strictly above the CLI 3s window: a
        // slow history read can no longer shrink watch to the
        // 1-2s floor that structurally killed it.
        assert_eq!(WATCH_TIMEOUT_SECS, 5);
        assert!(WATCH_TIMEOUT_SECS > 3);
        // No budget argument exists to deduct from; a failing
        // CLI still maps to Unknown, never Idle.
        let a = MuseAdapter {
            cli: vec!["/bin/false".into()],
            session_id: "s".into(),
        };
        assert_eq!(a.watch_state(), AdapterState::Unknown);
    }
    #[test]
    fn identity_failed() {
        let a = MuseAdapter {
            cli: vec![],
            session_id: String::new(),
        };
        assert!(matches!(a.send("hi", &[]), SendOutcome::Failed(_)));
    }
}
