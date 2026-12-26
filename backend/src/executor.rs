use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
#[derive(Debug)]
pub struct ExecResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}
pub async fn run(argv: &[String], timeout_secs: u64) -> Result<ExecResult, String> {
    if argv.is_empty() {
        return Err("empty argv".into());
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .env("PATH", "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    cmd.process_group(0);
    let child = cmd.spawn().map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
        Ok(Ok(o)) => Ok(ExecResult {
            exit_code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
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
}
