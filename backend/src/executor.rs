use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
fn search_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    for extra in [
        format!("{home}/.cargo/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/usr/bin".into(),
        "/bin".into(),
    ] {
        let p = PathBuf::from(extra);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}
fn search_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    for extra in [
        format!("{home}/.cargo/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/usr/bin".into(),
        "/bin".into(),
    ] {
        let p = PathBuf::from(extra);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}
fn resolve(prog: &str) -> Option<PathBuf> {
    for d in search_dirs() {
        let p = d.join(prog);
        if p.exists() {
            return Some(p);
        }
    }
    None
}
const ALLOW: &[&str] = &["echo", "git", "cargo", "node", "pwd", "ls", "sleep", "npm"];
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
    if argv[0].contains('/') {
        return Err("path not allowed".into());
    }
    if !ALLOW.contains(&argv[0].as_str()) {
        return Err(format!("not allowed: {}", argv[0]));
    }
    let exe = resolve(&argv[0]).ok_or("not found")?;
    let cwd = cwd.canonicalize().map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    let mut cmd = Command::new(&exe);
    cmd.args(&argv[1..])
        .current_dir(&cwd)
        .env_clear()
        .env(
            "PATH",
            search_dirs()
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(":"),
        )
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let pid = child.id().map(|v| v as i32).filter(|v| *v > 1);
    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
        Ok(Ok(o)) => Ok(ExecResult {
            exit_code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            duration_ms: start.elapsed().as_millis() as u64,
        }),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => {
            if let Some(pid) = pid {
                unsafe {
                    libc_kill(-pid);
                }
            }
            Err("timeout".into())
        }
    }
}
unsafe fn libc_kill(pgid: i32) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    kill(pgid, 9);
}
pub async fn agent_run(
    factory: &crate::factory::Factory,
    project_id: &str,
    argv: &[String],
    timeout_secs: u64,
) -> Result<ExecResult, String> {
    let p = factory.project(project_id).ok_or("unknown project")?;
    run_in(argv, timeout_secs, Path::new(&p.root)).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn runs_echo() {
        let r = run(&["echo".into(), "hi".into()], 5).await.unwrap();
        assert!(r.stdout.contains("hi"));
    }
    #[tokio::test]
    async fn whitelist_rejects() {
        assert!(run(&["rm".into()], 5).await.is_err());
        assert!(run(&["/bin/echo".into()], 5).await.is_err());
    }
    #[tokio::test]
    async fn cwd_applied() {
        let r = run_in(&["pwd".into()], 5, Path::new("/tmp")).await.unwrap();
        assert!(r.stdout.contains("tmp"));
    }
    #[tokio::test]
    async fn timeout_kills() {
        let r = run(&["sleep".into(), "5".into()], 1).await;
        assert!(r.is_err());
    }
}
