//! BRIDGE-2-0121 global collaboration start/stop gate.
//! Desired state persists in <data_dir>/collaboration-state.json,
//! decoupled from bridge.toml (0119 stamp) and nudge preference.
//! Missing file = running (first upgrade keeps original behavior);
//! corrupt file = stopped (fail-closed, never read agents first).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("collaboration-state.json")
}
pub fn is_stopped() -> bool {
    STOPPED.load(Ordering::SeqCst)
}
pub fn load(data_dir: &Path) -> bool {
    let stopped = match std::fs::read_to_string(state_path(data_dir)) {
        Ok(text) => !text.contains("\"running\""),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    };
    STOPPED.store(stopped, Ordering::SeqCst);
    stopped
}
pub fn set(data_dir: &Path, stopped: bool) -> std::io::Result<bool> {
    let desired = if stopped { "stopped" } else { "running" };
    let body = format!("{{\"version\":1,\"desired\":\"{desired}\"}}\n");
    let tmp = data_dir.join(".collaboration-state.tmp");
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
        set(&dir, false).unwrap();
        assert!(!load(&dir));
        std::fs::write(state_path(&dir), "garbage").unwrap();
        assert!(load(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        STOPPED.store(false, Ordering::SeqCst);
    }
}
