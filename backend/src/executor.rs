//! Rust Shell Executor (Issue44 / A04-A05): controlled argv execution
//! inside a registered project root. Reuses the V05 design: argv
//! direct exec, allowlist, env_clear with controlled PATH/HOME,
//! process-group timeout kill, concurrent bounded output drain.
//! Trusted project directory, not a filesystem sandbox.
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// Per-stream retained output cap. Pipes keep draining past the cap
/// so the child never deadlocks; excess is counted and flagged.
pub const OUTPUT_CAP: usize = 64 * 1024;
/// Finite concurrency; full load reports busy, never queues silently.
pub const MAX_CONCURRENT: usize = 4;
pub const MAX_TIMEOUT_SECS: u64 = 600;

fn valid_home() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if home.is_absolute() && home.is_dir() {
        Some(home)
    } else {
        None
    }
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = valid_home() {
        dirs.push(home.join(".cargo/bin"));
        // Discover installed Node versions instead of hardcoding one.
        let nvm = home.join(".nvm/versions/node");
        if let Ok(entries) = std::fs::read_dir(&nvm) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("bin"))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            versions.reverse();
            dirs.extend(versions);
        }
    }
    for d in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
    ] {
        dirs.push(PathBuf::from(d));
    }
    dirs.retain(|d| d.is_dir());
    dirs.dedup();
    dirs
}

fn resolve(prog: &str) -> Option<PathBuf> {
    for d in search_dirs() {
        let p = d.join(prog);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

const ALLOW: &[&str] = &["echo", "git", "cargo", "node", "pwd", "ls", "sleep", "npm"];

pub fn allowed_commands() -> &'static [&'static str] {
    ALLOW
}

/// Startup/call-time tool discovery: name -> absolute path if found.
pub fn discover_tools() -> Vec<(&'static str, Option<PathBuf>)> {
    ALLOW.iter().map(|name| (*name, resolve(name))).collect()
}

/// Validate argv against the allowlist and resolve the executable.
/// Zero execution happens on any error here.
pub fn validate(argv: &[String]) -> Result<PathBuf, String> {
    if argv.is_empty() {
        return Err("empty argv".into());
    }
    if argv[0].contains('/') {
        return Err("command path not allowed".into());
    }
    if !ALLOW.contains(&argv[0].as_str()) {
        return Err(format!("command not allowed: {}", argv[0]));
    }
    resolve(&argv[0]).ok_or_else(|| format!("tool not found: {}", argv[0]))
}

#[derive(Debug, Clone)]
pub struct ExecResult {
    /// succeeded | failed | timed_out | spawn_failed | unknown
    pub status: String,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub duration_ms: u64,
}

async fn drain<R: tokio::io::AsyncRead + Unpin>(mut reader: R) -> (Vec<u8>, bool) {
    let mut kept: Vec<u8> = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if kept.len() < OUTPUT_CAP {
                    let take = (OUTPUT_CAP - kept.len()).min(n);
                    kept.extend_from_slice(&buf[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
        }
    }
    (kept, truncated)
}

/// Kill a process group; true when signalled or already gone
/// (ESRCH). Any other failure is a real cleanup failure.
unsafe fn libc_kill(pgid: i32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if kill(pgid, 9) == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(3)
}

/// True while any member of the process group still exists.
unsafe fn group_alive(pgid: i32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if kill(pgid, 0) == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

pub async fn run(argv: &[String], timeout_secs: u64) -> Result<ExecResult, String> {
    run_in(argv, timeout_secs, Path::new(".")).await
}

pub async fn run_in(argv: &[String], timeout_secs: u64, cwd: &Path) -> Result<ExecResult, String> {
    run_in_cancellable(argv, timeout_secs, cwd, None).await
}

/// Execute with a finite timeout and optional shutdown cancellation.
/// Timeout/shutdown kills the whole process group and waits for the
/// child to be reaped; pipe drain is bounded. Validation failures
/// return Err before any spawn; spawn failure is a terminal result.
pub async fn run_in_cancellable(
    argv: &[String],
    timeout_secs: u64,
    cwd: &Path,
    shutdown: Option<tokio_util::sync::CancellationToken>,
) -> Result<ExecResult, String> {
    if shutdown.as_ref().is_some_and(|t| t.is_cancelled()) {
        return Ok(ExecResult {
            status: "unknown".into(),
            exit_code: None,
            signal: None,
            stdout: String::new(),
            stderr: "shutdown before spawn: not executed".into(),
            stdout_truncated: false,
            stderr_truncated: false,
            duration_ms: 0,
        });
    }
    let exe = validate(argv)?;
    let cwd = cwd
        .canonicalize()
        .map_err(|e| format!("project root invalid: {e}"))?;
    if !cwd.is_dir() {
        return Err("project root not a directory".into());
    }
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
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(home) = valid_home() {
        cmd.env("HOME", home);
    }
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Ok(ExecResult {
                status: "spawn_failed".into(),
                exit_code: None,
                signal: None,
                stdout: String::new(),
                stderr: format!("spawn failed: {e}"),
                stdout_truncated: false,
                stderr_truncated: false,
                duration_ms: start.elapsed().as_millis() as u64,
            });
        }
    };
    let pid = child.id().map(|v| v as i32).filter(|v| *v > 1);
    let out_task = child.stdout.take().map(|r| tokio::spawn(drain(r)));
    let err_task = child.stderr.take().map(|r| tokio::spawn(drain(r)));
    // One deadline covers execution AND pipe drain: a parent that
    // exits while a same-group child holds the pipes does not
    // succeed past the deadline; the group is cleaned up bounded
    // and the result reports unknown instead of masking it.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs.max(1));
    enum Outcome {
        Exited(std::io::Result<std::process::ExitStatus>),
        TimedOut,
        Shutdown,
    }
    let outcome = match &shutdown {
        Some(token) => {
            tokio::select! {
                r = tokio::time::timeout_at(deadline, child.wait()) => match r {
                    Ok(r) => Outcome::Exited(r),
                    Err(_) => Outcome::TimedOut,
                },
                _ = token.cancelled() => Outcome::Shutdown,
            }
        }
        None => match tokio::time::timeout_at(deadline, child.wait()).await {
            Ok(r) => Outcome::Exited(r),
            Err(_) => Outcome::TimedOut,
        },
    };
    let mut cleanup_note = String::new();
    let exited = matches!(outcome, Outcome::Exited(_));
    let (mut status, exit_code, signal) = match outcome {
        Outcome::Exited(Ok(st)) => {
            #[cfg(unix)]
            let signal = {
                use std::os::unix::process::ExitStatusExt;
                st.signal()
            };
            #[cfg(not(unix))]
            let signal = None;
            (
                if st.success() { "succeeded" } else { "failed" }.to_string(),
                st.code(),
                signal,
            )
        }
        Outcome::Exited(Err(e)) => {
            cleanup_note = format!("wait failed: {e}");
            ("unknown".to_string(), None, None)
        }
        Outcome::TimedOut | Outcome::Shutdown => {
            let killed = pid.map(|pid| unsafe { libc_kill(-pid) }).unwrap_or(false);
            let reaped = matches!(
                tokio::time::timeout(Duration::from_secs(2), child.wait()).await,
                Ok(Ok(_))
            );
            if !killed || !reaped {
                cleanup_note = format!(
                    "cleanup incomplete: group_kill_ok={killed} child_reaped={reaped}"
                );
                ("unknown".to_string(), None, None)
            } else if matches!(outcome, Outcome::TimedOut) {
                ("timed_out".to_string(), None, None)
            } else {
                ("unknown".to_string(), None, None)
            }
        }
    };
    // Each drain handle is taken exactly once when finished and
    // its result stored independently: a completed stdout is
    // never polled again while stderr is still held (and vice
    // versa), so a deadline/shutdown interruption cannot panic
    // or lose the finished side.
    struct Drains {
        out: Option<tokio::task::JoinHandle<(Vec<u8>, bool)>>,
        err: Option<tokio::task::JoinHandle<(Vec<u8>, bool)>>,
        out_res: Option<(Vec<u8>, bool)>,
        err_res: Option<(Vec<u8>, bool)>,
    }
    impl Drains {
        async fn collect(
            &mut self,
            until: tokio::time::Instant,
            shutdown: &Option<tokio_util::sync::CancellationToken>,
        ) -> &'static str {
            loop {
                if self.out.as_ref().is_some_and(|t| t.is_finished()) {
                    self.out_res = Some(
                        self.out
                            .take()
                            .unwrap()
                            .await
                            .unwrap_or((Vec::new(), true)),
                    );
                }
                if self.err.as_ref().is_some_and(|t| t.is_finished()) {
                    self.err_res = Some(
                        self.err
                            .take()
                            .unwrap()
                            .await
                            .unwrap_or((Vec::new(), true)),
                    );
                }
                if self.out.is_none() && self.err.is_none() {
                    return "done";
                }
                if shutdown.as_ref().is_some_and(|t| t.is_cancelled()) {
                    return "shutdown";
                }
                if tokio::time::Instant::now() >= until {
                    return "deadline";
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        fn abort(&self) {
            if let Some(t) = &self.out {
                t.abort();
            }
            if let Some(t) = &self.err {
                t.abort();
            }
        }
    }
    let mut drains = Drains {
        out: out_task,
        err: err_task,
        out_res: None,
        err_res: None,
    };
    if exited {
        // Parent exited: drain AND same-group cleanup must finish
        // by the deadline and respond to shutdown. Pipe EOF alone
        // does not prove the group is gone (stdio=null child).
        let phase = drains.collect(deadline, &shutdown).await;
        let group_left = pid.is_some_and(|pid| unsafe { group_alive(-pid) });
        if phase == "done" && group_left {
            // Wait bounded for the group to finish on its own.
            let mut waited = "deadline";
            loop {
                if !pid.is_some_and(|pid| unsafe { group_alive(-pid) }) {
                    waited = "done";
                    break;
                }
                if shutdown.as_ref().is_some_and(|t| t.is_cancelled()) {
                    waited = "shutdown";
                    break;
                }
                if tokio::time::Instant::now() >= deadline {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            if waited != "done" {
                let killed = pid.map(|pid| unsafe { libc_kill(-pid) }).unwrap_or(false);
                cleanup_note = format!(
                    "process group still running after parent exit ({waited}); group cleanup kill_ok={killed}"
                );
                status = "unknown".to_string();
            }
        } else if phase != "done" {
            let killed = pid.map(|pid| unsafe { libc_kill(-pid) }).unwrap_or(false);
            cleanup_note = format!(
                "output pipes held past {phase}; group cleanup kill_ok={killed}"
            );
            status = "unknown".to_string();
            let grace = tokio::time::Instant::now() + Duration::from_secs(2);
            if drains.collect(grace, &None).await != "done" {
                drains.abort();
            }
        }
    } else {
        // Timeout/shutdown already killed the group: bounded
        // grace to observe pipe closure.
        let grace = tokio::time::Instant::now() + Duration::from_secs(2);
        if drains.collect(grace, &None).await != "done" {
            drains.abort();
            if cleanup_note.is_empty() {
                cleanup_note = "pipe drain did not close after group kill".into();
            }
            status = "unknown".to_string();
        }
    }
    let (out, out_trunc) = drains.out_res.unwrap_or((Vec::new(), true));
    let (err, err_trunc) = drains.err_res.unwrap_or((Vec::new(), true));
    let mut stderr = String::from_utf8_lossy(&err).into_owned();
    if !cleanup_note.is_empty() {
        if !stderr.is_empty() {
            stderr.push('\n');
        }
        stderr.push_str(&cleanup_note);
    }
    Ok(ExecResult {
        status,
        exit_code,
        signal,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr,
        stdout_truncated: out_trunc,
        stderr_truncated: err_trunc,
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

pub async fn agent_run(
    factory: &crate::factory::Factory,
    project_id: &str,
    argv: &[String],
    timeout_secs: u64,
) -> Result<ExecResult, String> {
    agent_run_cancellable(factory, project_id, argv, timeout_secs, None).await
}

/// The single formal execution chain: registered project lookup
/// then run_in. REST and internal callers share this entry.
pub async fn agent_run_cancellable(
    factory: &crate::factory::Factory,
    project_id: &str,
    argv: &[String],
    timeout_secs: u64,
    shutdown: Option<tokio_util::sync::CancellationToken>,
) -> Result<ExecResult, String> {
    let p = factory
        .project(project_id)
        .await
        .map_err(|e| e.to_string())?;
    run_in_cancellable(argv, timeout_secs, Path::new(&p.root), shutdown).await
}

/// Shared execution gate: finite concurrency plus shutdown state.
/// Owned by ApiState; main wires the existing shutdown token in.
#[derive(Clone)]
pub struct ShellService {
    semaphore: std::sync::Arc<tokio::sync::Semaphore>,
    accepting: std::sync::Arc<AtomicBool>,
    /// Serializes claim against shutdown/close: once closed, no
    /// new claim is taken, so no running row is left ownerless.
    claim_gate: std::sync::Arc<tokio::sync::Mutex<bool>>,
    pub shutdown: tokio_util::sync::CancellationToken,
}

impl ShellService {
    pub fn new() -> Self {
        Self::with_token(tokio_util::sync::CancellationToken::new())
    }
    pub fn with_token(shutdown: tokio_util::sync::CancellationToken) -> Self {
        Self {
            semaphore: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT)),
            accepting: std::sync::Arc::new(AtomicBool::new(true)),
            claim_gate: std::sync::Arc::new(tokio::sync::Mutex::new(false)),
            shutdown,
        }
    }
    pub fn accepting(&self) -> bool {
        self.accepting.load(Ordering::SeqCst) && !self.shutdown.is_cancelled()
    }
    pub fn try_acquire(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.semaphore.clone().try_acquire_owned().ok()
    }
    /// Fail closed (e.g. startup recovery failed): stop accepting
    /// new executions; GET of existing records is unaffected.
    pub fn close(&self) {
        self.accepting.store(false, Ordering::SeqCst);
        if let Ok(mut closed) = self.claim_gate.try_lock() {
            *closed = true;
        }
    }
    /// Hold across the claim commit; None when closing/closed.
    pub async fn claim_gate(&self) -> Option<tokio::sync::OwnedMutexGuard<bool>> {
        let guard = self.claim_gate.clone().lock_owned().await;
        if *guard || !self.accepting() {
            None
        } else {
            Some(guard)
        }
    }
    pub fn running(&self) -> usize {
        MAX_CONCURRENT - self.semaphore.available_permits()
    }
    /// Stop accepting and wait (bounded) for in-flight executions to
    /// land their results before the Factory closes.
    pub async fn drain(&self, bound: Duration) {
        self.accepting.store(false, Ordering::SeqCst);
        {
            let mut closed = self.claim_gate.lock().await;
            *closed = true;
        }
        let sem = self.semaphore.clone();
        let _ = tokio::time::timeout(bound, async move {
            let _permits = sem
                .acquire_many(MAX_CONCURRENT as u32)
                .await
                .expect("semaphore open");
        })
        .await;
    }
}

impl Default for ShellService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn runs_echo() {
        let r = run(&["echo".into(), "hi".into()], 5).await.unwrap();
        assert!(r.stdout.contains("hi"));
        assert_eq!(r.status, "succeeded");
        assert_eq!(r.exit_code, Some(0));
    }
    #[tokio::test]
    async fn whitelist_rejects() {
        assert!(run(&["rm".into()], 5).await.is_err());
        assert!(run(&["/bin/echo".into()], 5).await.is_err());
        assert!(validate(&["sh".into(), "-c".into(), "echo hi".into()]).is_err());
    }
    #[tokio::test]
    async fn cwd_applied() {
        let r = run_in(&["pwd".into()], 5, Path::new("/tmp")).await.unwrap();
        assert!(r.stdout.contains("tmp"));
    }
    #[tokio::test]
    async fn timeout_kills() {
        let r = run(&["sleep".into(), "5".into()], 1).await.unwrap();
        assert_eq!(r.status, "timed_out");
        assert_eq!(r.exit_code, None);
        assert!(r.duration_ms < 4000);
    }
    #[tokio::test]
    async fn nonzero_exit_is_real() {
        let r = run(
            &["node".into(), "-e".into(), "process.exit(7)".into()],
            5,
        )
        .await
        .unwrap();
        assert_eq!(r.status, "failed");
        assert_eq!(r.exit_code, Some(7));
    }
    #[tokio::test]
    async fn large_output_truncates_without_deadlock() {
        let script = "process.stdout.write('x'.repeat(300000));process.stderr.write('y'.repeat(300000))";
        let r = run(&["node".into(), "-e".into(), script.into()], 10)
            .await
            .unwrap();
        assert_eq!(r.status, "succeeded");
        assert_eq!(r.stdout.len(), OUTPUT_CAP);
        assert_eq!(r.stderr.len(), OUTPUT_CAP);
        assert!(r.stdout_truncated && r.stderr_truncated);
    }
    fn pid_alive(pid: i32) -> bool {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        unsafe { kill(pid, 0) == 0 }
    }
    #[tokio::test]
    async fn process_group_cleanup_boundaries() {
        // (name, script, timeout_secs, cancel_after_ms, expected)
        let cases: Vec<(&str, &str, u64, Option<u64>, &str)> = vec![
            (
                "parent exits, child holds both pipes",
                "const{spawn}=require('child_process');const c=spawn('sleep',['30'],{stdio:'inherit'});console.log(c.pid);c.unref()",
                2,
                None,
                "unknown",
            ),
            (
                "timeout kills child process group",
                "const{spawn}=require('child_process');const c=spawn('sleep',['30'],{stdio:'inherit'});console.log(c.pid);setTimeout(()=>{},30000)",
                1,
                None,
                "timed_out",
            ),
            (
                "parent exits, child holds stderr only",
                "const{spawn}=require('child_process');const c=spawn('sleep',['30'],{stdio:['ignore','ignore','inherit']});console.log(c.pid);c.unref()",
                2,
                None,
                "unknown",
            ),
            (
                "shutdown during drain after parent exit",
                "const{spawn}=require('child_process');const c=spawn('sleep',['30'],{stdio:'inherit'});console.log(c.pid);c.unref()",
                30,
                Some(700),
                "unknown",
            ),
            (
                "parent exits, stdio=null child",
                "const{spawn}=require('child_process');const c=spawn('sleep',['30'],{stdio:'ignore'});console.log(c.pid);c.unref()",
                2,
                None,
                "unknown",
            ),
        ];
        for (name, script, timeout, cancel_ms, expected) in cases {
            let token = tokio_util::sync::CancellationToken::new();
            if let Some(ms) = cancel_ms {
                let t = token.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    t.cancel();
                });
            }
            let r = run_in_cancellable(
                &["node".into(), "-e".into(), script.into()],
                timeout,
                Path::new("."),
                Some(token),
            )
            .await
            .unwrap();
            println!("{name}: {r:?}");
            assert_eq!(r.status, expected, "{name}: {r:?}");
            assert!(r.duration_ms < 6000, "{name}: {r:?}");
            let child_pid: i32 = r
                .stdout
                .trim()
                .lines()
                .next()
                .unwrap_or_else(|| panic!("{name}: no child pid in {r:?}"))
                .parse()
                .unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(!pid_alive(child_pid), "{name}: child {child_pid} alive");
        }
    }
    #[test]
    fn tools_discovered_without_hardcoded_node_version() {
        let tools = discover_tools();
        assert_eq!(tools.len(), ALLOW.len());
        for (name, path) in &tools {
            if let Some(p) = path {
                assert!(p.is_absolute(), "{name}");
            }
        }
        assert!(tools.iter().any(|(n, p)| *n == "git" && p.is_some()));
    }
}
