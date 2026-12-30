//! BRIDGE-2-0121 global collaboration start/stop gate.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

static STOPPED: AtomicBool = AtomicBool::new(false);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn state_path(data_dir: &Path) -> PathBuf { data_dir.join("collaboration-state.json") }
pub fn is_stopped() -> bool { STOPPED.load(Ordering::SeqCst) }
pub fn in_flight() -> usize { IN_FLIGHT.load(Ordering::SeqCst) }
pub fn effective() -> &'static str {
    if !is_stopped() { "running" }
    else if in_flight() > 0 { "stopping" } else { "stopped" }
}
pub struct Guard;
impl Drop for Guard { fn drop(&mut self) { IN_FLIGHT.fetch_sub(1, Ordering::SeqCst); } }
/// Enter a new collaboration operation; None when stopping/stopped.
pub fn enter() -> Option<Guard> {
    if is_stopped() { return None; }
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    if is_stopped() { IN_FLIGHT.fetch_sub(1, Ordering::SeqCst); return None; }
    Some(Guard)
}
pub fn load(data_dir: &Path) -> bool {
    let stopped = match std::fs::read_to_string(state_path(data_dir)) {
        Ok(text) => {
            let v: Result<serde_json::Value, _> = serde_json::from_str(&text);
            match v {
                Ok(v) if v.get("version").and_then(|x| x.as_u64()) == Some(1) => {
                    match v.get("desired").and_then(|x| x.as_str()) {
                        Some("running") => false,
                        Some("stopped") => true,
                        _ => true,
                    }
                }
                _ => true,
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    };
    STOPPED.store(stopped, Ordering::SeqCst);
    stopped
}
pub fn set(data_dir: &Path, stopped: bool) -> std::io::Result<bool> {
    let _lock = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let desired = if stopped { "stopped" } else { "running" };
    let body = serde_json::json!({"version":1,"desired":desired}).to_string() + "\n";
    let tmp = data_dir.join(format!(".collaboration-state.{}.tmp", std::process::id()));
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, state_path(data_dir))?;
    STOPPED.store(stopped, Ordering::SeqCst);
    Ok(stopped)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persist_roundtrip_and_missing_is_running() {
        let dir = std::env::temp_dir().join(format!("collab-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!load(&dir));
        set(&dir, true).unwrap();
        assert!(load(&dir) && is_stopped());
        assert!(enter().is_none());
        set(&dir, false).unwrap();
        assert!(!load(&dir));
        let g = enter().expect("running enter");
        set(&dir, true).unwrap();
        assert_eq!(effective(), "stopping");
        drop(g);
        assert_eq!(effective(), "stopped");
        for bad in ["garbage", "{\"version\":2,\"desired\":\"running\"}",
                    "{\"version\":1,\"desired\":\"x\"}", "{\"desired\":\"running\"}"] {
            std::fs::write(state_path(&dir), bad).unwrap();
            assert!(load(&dir), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        STOPPED.store(false, Ordering::SeqCst);
    }
}
