use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
const ALLOW: &[&str] = &["echo", "git", "cargo", "node", "pwd", "ls"];
#[derive(Debug)]
pub struct ExecResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}
pub async fn run(argv: &[String], timeout_secs: u64) -> Result<ExecResult, String> {
    run_in(argv, timeout_secs, Path::new(".")).await
}
pub async fn run_in(argv: &[String], timeout_secs: u64, cwd: &Path) -> Result<ExecResult, String> {
    if argv.is_empty() {
        return Err("empty argv".into());
    }
    let prog = Path::new(&argv[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if !ALLOW.contains(&prog) {
        return Err(format!("not allowed: {prog}"));
    }
    let start = std::time::Instant::now();
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin")
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let child = cmd.spawn().map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
        Ok(Ok(o)) => Ok(ExecResult {
            exit_code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            duration_ms: start.elapsed().as_millis() as u64,
        }),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timeout".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn runs_echo() {
        let r = run(&["echo".into(), "hi".into()], 5).await.unwrap();
        assert_eq!(r.exit_code, 0);
        assert!(r.stdout.contains("hi"));
    }
    #[tokio::test]
    async fn empty_rejected() {
        assert!(run(&[], 5).await.is_err());
    }
    #[tokio::test]
    async fn whitelist_rejects() {
        assert!(run(&["rm".into(), "-rf".into(), "/".into()], 5)
            .await
            .is_err());
    }
    #[tokio::test]
    async fn cwd_applied() {
        let r = run_in(&["pwd".into()], 5, Path::new("/tmp")).await.unwrap();
        assert!(r.stdout.contains("tmp"));
    }
}
