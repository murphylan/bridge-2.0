use serde::Deserialize;
use std::path::{Path, PathBuf};
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Services {
    pub nats_bin: Option<PathBuf>,
    pub nats_store_dir: Option<PathBuf>,
    pub node_bin: Option<PathBuf>,
    pub web_dir: Option<PathBuf>,
    pub state_file: Option<PathBuf>,
    pub runtime_enabled: Option<bool>,
    pub nudge_enabled: Option<bool>,
    pub ax_bin_dir: Option<PathBuf>,
    pub gpt_bundle_id: Option<String>,
    pub muse_cli_cmd: Option<String>,
    pub muse_session_id: Option<String>,
    pub pm_pause_file: Option<PathBuf>,
    pub api_token_file: Option<PathBuf>,
    pub nats_token_file: Option<PathBuf>,
}
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Config {
    pub data_dir: PathBuf,
    pub api_port: u16,
    pub web_port: u16,
    pub nats_url: String,
    pub heartbeat_secs: u64,
    #[serde(default)]
    pub services: Services,
}
#[derive(Debug, Default, Deserialize)]
struct ConfigOverrides {
    data_dir: Option<PathBuf>,
    api_port: Option<u16>,
    web_port: Option<u16>,
    nats_url: Option<String>,
    heartbeat_secs: Option<u64>,
    services: Option<Services>,
}
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("read config: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}
impl Config {
    pub fn defaults() -> Result<Self, ConfigError> {
        Self::resolve(
            ConfigOverrides::default(),
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }
    // Match the CLI and Backend: explicit config must exist; otherwise
    // consult the stable default location before falling back to base defaults.
    pub fn effective_path() -> Result<Option<PathBuf>, ConfigError> {
        if let Some(p) = std::env::var_os("BRIDGE_CONFIG") {
            return Ok(Some(std::fs::canonicalize(PathBuf::from(p))?));
        }
        let p = Self::defaults()?.data_dir.join("bridge.toml");
        if p.try_exists()? { Ok(Some(std::fs::canonicalize(p)?)) } else { Ok(None) }
    }
    pub fn load_effective() -> Result<Self, ConfigError> {
        match Self::effective_path()? {
            Some(p) => Self::load(&p),
            None => Self::defaults(),
        }
    }
    pub fn managed_nats_port(&self) -> Result<u16, ConfigError> {
        let port = self.nats_url.strip_prefix("nats://127.0.0.1:")
            .or_else(|| self.nats_url.strip_prefix("nats://localhost:"))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0 && *p != self.api_port && *p != self.web_port)
            .ok_or_else(|| ConfigError::Invalid("managed NATS requires a distinct loopback port".into()))?;
        Ok(port)
    }
    /// A07: dedicated NATS token, independent of REST token. Private
    /// 0600 file only; never logged/serialized. Missing/bad = error,
    /// no unauthenticated fallback in managed production.
    /// Shared credential-file validation (A07): the checked object is
    /// the read object. Opens once, fstats the handle, requires a
    /// regular single-link private (0600-class) file owned by the
    /// effective uid (trusted owner), and rejects symlink/replacement
    /// by comparing handle metadata with the path metadata.
    pub fn credential_file(path: &Path) -> Result<String, ConfigError> {
        use std::io::Read as _;
        use std::os::unix::fs::MetadataExt;
        extern "C" { fn geteuid() -> u32; }
        let bad = || ConfigError::Invalid("credential file must be private and owned by the effective user".into());
        let before = std::fs::symlink_metadata(path).map_err(|_| bad())?;
        // Type pre-check BEFORE open: opening a FIFO (or device/socket)
        // for reading blocks until a writer appears, hanging startup.
        if !before.is_file() || before.file_type().is_symlink() {
            return Err(bad());
        }
        // O_NONBLOCK closes the check/open race (path swapped for a FIFO
        // after the pre-check); harmless on regular files. Post-open
        // identity/owner/mode checks below remain authoritative.
        use std::os::unix::fs::OpenOptionsExt as _;
        #[cfg(target_os = "macos")]
        const O_NONBLOCK: i32 = 0x0004;
        #[cfg(not(target_os = "macos"))]
        const O_NONBLOCK: i32 = 0o4000;
        let mut f = std::fs::OpenOptions::new().read(true)
            .custom_flags(O_NONBLOCK).open(path).map_err(|_| bad())?;
        let m = f.metadata().map_err(|_| bad())?;
        // SAFETY: geteuid has no preconditions and cannot fail.
        let euid = unsafe { geteuid() };
        if !before.is_file() || before.file_type().is_symlink()
            || !m.is_file() || m.nlink() != 1 || m.mode() & 0o077 != 0
            || m.uid() != euid
            || before.dev() != m.dev() || before.ino() != m.ino()
            || before.uid() != m.uid() || before.mode() != m.mode()
        {
            return Err(bad());
        }
        let mut raw = String::new();
        f.read_to_string(&mut raw).map_err(|_| bad())?;
        let t = raw.trim();
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\') {
            return Err(ConfigError::Invalid("credential missing or invalid".into()));
        }
        Ok(t.to_string())
    }
    pub fn nats_token(&self) -> Result<String, ConfigError> {
        let p = self.services.nats_token_file.as_ref()
            .ok_or_else(|| ConfigError::Invalid("nats_token_file required".into()))?;
        let t = Self::credential_file(p)?;
        if t.len() < 16 {
            return Err(ConfigError::Invalid("nats token missing or invalid".into()));
        }
        // Independence by value, not only by path: direct Backend
        // startup must not reuse the REST token from its file or from
        // BRIDGE_API_TOKEN (CLI preflight uses this same entry).
        if let Some(api) = &self.services.api_token_file {
            let api_t = Self::credential_file(api)?;
            if api_t == t {
                return Err(ConfigError::Invalid("nats token must differ from api token".into()));
            }
        }
        if let Ok(env_t) = std::env::var("BRIDGE_API_TOKEN") {
            if env_t.trim() == t {
                return Err(ConfigError::Invalid("nats token must differ from api token".into()));
            }
        }
        Ok(t)
    }
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let overrides = match std::fs::read_to_string(path) {
            Ok(c) => toml::from_str(&c)?,
            Err(e) => return Err(e.into()),
        };
        Self::resolve(overrides, std::env::var_os("HOME").map(PathBuf::from))
    }
    fn resolve(overrides: ConfigOverrides, home: Option<PathBuf>) -> Result<Self, ConfigError> {
        let data_dir = match overrides.data_dir {
            Some(p) => p,
            None => home
                .filter(|p| p.is_absolute())
                .ok_or_else(|| {
                    ConfigError::Invalid(
                        "HOME must be set to an absolute path when data_dir is not configured"
                            .into(),
                    )
                })?
                .join(".bridge-2.0"),
        };
        let config = Self {
            data_dir,
            api_port: overrides.api_port.unwrap_or(18765),
            web_port: overrides.web_port.unwrap_or(13200),
            nats_url: overrides
                .nats_url
                .unwrap_or_else(|| "nats://127.0.0.1:14222".into()),
            heartbeat_secs: overrides.heartbeat_secs.unwrap_or(5),
            services: overrides.services.unwrap_or_default(),
        };
        config.validate()?;
        Ok(config)
    }
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.data_dir.is_absolute() {
            return Err(ConfigError::Invalid(
                "data_dir must be an absolute path".into(),
            ));
        }
        if self.api_port == 0 || self.web_port == 0 || self.api_port == self.web_port {
            return Err(ConfigError::Invalid(
                "ports must be nonzero and distinct".into(),
            ));
        }
        if !self.nats_url.starts_with("nats://") {
            return Err(ConfigError::Invalid(
                "nats_url must start with nats://".into(),
            ));
        }
        for p in [&self.services.nats_bin, &self.services.nats_store_dir,
            &self.services.node_bin, &self.services.web_dir, &self.services.state_file,
            &self.services.ax_bin_dir, &self.services.pm_pause_file, &self.services.api_token_file,
            &self.services.nats_token_file]
            .into_iter().flatten() {
            if !p.is_absolute() {
                return Err(ConfigError::Invalid("service paths must be absolute".into()));
            }
        }
        if self.heartbeat_secs == 0 {
            return Err(ConfigError::Invalid("heartbeat_secs must be > 0".into()));
        }
        Ok(())
    }
}
// All settings writes use the same config file selected by the CLI.
// Preserve syntax/comments/unknown keys; never serialize the resolved defaults.
static PM_CONFIG_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PM_TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn managed_pm_config(c: &Config) -> Result<bool, ConfigError> {
    if c.services.runtime_enabled != Some(true) {
        return Err(ConfigError::Invalid("PM runtime not enabled".into()));
    }
    c.services.nudge_enabled.ok_or_else(|| ConfigError::Invalid("PM mode missing".into()))
}

pub fn saved_nudge_enabled() -> Result<bool, ConfigError> {
    let path = Config::effective_path()?.ok_or_else(|| ConfigError::Invalid("managed config missing".into()))?;
    managed_pm_config(&Config::load(&path)?)
}

pub fn save_nudge_enabled(value: bool) -> Result<bool, ConfigError> {
    let path = Config::effective_path()?.ok_or_else(|| ConfigError::Invalid("managed config missing".into()))?;
    save_nudge_at(&path, value)
}

fn config_conflict() -> ConfigError {
    ConfigError::Invalid("configuration conflict".into())
}

fn same_config_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.is_file() && b.is_file()
        && a.dev() == b.dev() && a.ino() == b.ino()
        && a.len() == b.len() && a.mode() == b.mode()
        && a.uid() == b.uid() && a.gid() == b.gid()
        && a.mtime() == b.mtime() && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime() && a.ctime_nsec() == b.ctime_nsec()
}

fn save_nudge_at(path: &Path, value: bool) -> Result<bool, ConfigError> {
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::sync::atomic::Ordering;
    let _guard = PM_CONFIG_WRITE.lock().map_err(|_| config_conflict())?;
    let mut original = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    original.try_lock().map_err(|_| config_conflict())?;
    let meta = original.metadata()?;
    if !same_config_file(&meta, &std::fs::symlink_metadata(path)?) || meta.nlink() != 1 {
        return Err(config_conflict());
    }
    let mut content = String::new();
    original.read_to_string(&mut content)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let before = Config::resolve(toml::from_str(&content)?, home.clone())?;
    let old_value = managed_pm_config(&before)?;
    if old_value == value {
        if !same_config_file(&meta, &std::fs::symlink_metadata(path)?) || std::fs::read(path)? != content.as_bytes() {
            return Err(config_conflict());
        }
        return Ok(value); // no write or timestamp change
    }
    // Replace exactly the boolean bytes via ImDocument span;
    // every other byte stays identical.
    let doc = content.parse::<toml_edit::ImDocument<String>>()
        .map_err(|_| ConfigError::Invalid("invalid configuration".into()))?;
    let entry = doc.get("services").and_then(toml_edit::Item::as_table_like)
        .and_then(|table| table.get("nudge_enabled"))
        .ok_or_else(|| ConfigError::Invalid("PM mode missing".into()))?;
    if entry.as_bool().is_none() {
        return Err(ConfigError::Invalid("PM mode missing".into()));
    }
    let span = entry.as_value().and_then(|v| v.span())
        .ok_or_else(|| ConfigError::Invalid("invalid configuration".into()))?;
    let mut updated = String::with_capacity(content.len());
    updated.push_str(&content[..span.start]);
    updated.push_str(if value { "true" } else { "false" });
    updated.push_str(&content[span.end..]);
    let mut expected = before.clone();
    expected.services.nudge_enabled = Some(value);
    if Config::resolve(toml::from_str(&updated)?, home)? != expected {
        return Err(ConfigError::Invalid("unexpected configuration change".into()));
    }
    let parent = path.parent().ok_or_else(|| ConfigError::Invalid("invalid configuration path".into()))?;
    let seq = PM_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".bridge-pm-{}-{seq}.tmp", std::process::id()));
    // create_new rejects existing files/symlinks; mode starts private.
    let mut output = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
    let result = (|| {
        let prepared = output.metadata()?;
        if prepared.uid() != meta.uid() || prepared.gid() != meta.gid() {
            return Err(ConfigError::Invalid("configuration ownership mismatch".into()));
        }
        output.write_all(updated.as_bytes())?;
        output.set_permissions(std::fs::Permissions::from_mode(meta.mode() & 0o7777))?;
        output.sync_all()?;
        // Detect edits/replacements by non-cooperating editors before commit.
        let current = std::fs::symlink_metadata(path)?;
        if !same_config_file(&meta, &current)
            || std::fs::read(path)? != content.as_bytes()
            || !same_config_file(&meta, &std::fs::symlink_metadata(path)?) {
            return Err(config_conflict());
        }
        // Same-directory rename commits the fully validated file in one step.
        std::fs::rename(&temp, path)?;
        Ok(value)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    fn resolve(content: &str, home: Option<&str>) -> Result<Config, ConfigError> {
        Config::resolve(toml::from_str(content)?, home.map(PathBuf::from))
    }
    #[test]
    fn defaults_valid() {
        let c = resolve("", Some("/home/test")).unwrap();
        assert_eq!(c.data_dir, PathBuf::from("/home/test/.bridge-2.0"));
        assert_eq!(c.api_port, 18765);
        assert_eq!(c.managed_nats_port().unwrap(), 14222);
        let mut invalid = c.clone();
        invalid.nats_url = "nats://example.com:14222".into();
        assert!(invalid.managed_nats_port().is_err());
        invalid.nats_url = format!("nats://127.0.0.1:{}", c.api_port);
        assert!(invalid.managed_nats_port().is_err());
    }
    #[test]
    fn missing_home_returns_error() {
        assert!(matches!(resolve("", None), Err(ConfigError::Invalid(_))));
    }
    #[test]
    fn relative_home_returns_error() {
        assert!(matches!(
            resolve("", Some("relative")),
            Err(ConfigError::Invalid(_))
        ));
    }
    #[test]
    fn explicit_absolute_data_dir_without_home() {
        let c = resolve("data_dir = '/tmp/bridge-test'", None).unwrap();
        assert_eq!(c.data_dir, PathBuf::from("/tmp/bridge-test"));
    }
    #[test]
    fn relative_data_dir_rejected() {
        assert!(resolve("data_dir = 'relative'", Some("/home/test")).is_err());
    }
    #[test]
    fn partial_override() {
        let c = resolve("api_port = 9000", Some("/home/test")).unwrap();
        assert_eq!(c.api_port, 9000);
        assert_eq!(c.web_port, 13200);
    }
    #[test]
    fn invalid_values_rejected() {
        for content in [
            "api_port = 0",
            "api_port = 1\nweb_port = 1",
            "heartbeat_secs = 0",
            "[services]\nnode_bin = 'relative'",
            "nats_url = 'invalid'",
        ] {
            assert!(resolve(content, Some("/home/test")).is_err(), "{content}");
        }
    }
    #[test]
    fn malformed_toml_rejected() {
        assert!(matches!(
            resolve("api_port = [", Some("/home/test")),
            Err(ConfigError::Parse(_))
        ));
    }
    #[test]
    fn missing_file_returns_error() {
        let path = std::env::temp_dir().join(format!("bridge-config-missing-{}.toml", std::process::id()));
        assert!(!path.exists());
        assert!(Config::load(&path).is_err());
    }
    #[test]
    fn io_error_not_default() {
        assert!(matches!(
            Config::load(&std::env::temp_dir()),
            Err(ConfigError::Io(_))
        ));
    }

    #[test]
    fn credential_file_requires_private_owned_and_independent() {
        use std::os::unix::fs::PermissionsExt;
        let dir = pm_fixture("cred", "data_dir = '/tmp/bridge-test'");
        let dir = dir.parent().unwrap().to_path_buf();
        let nats = dir.join("nats.token"); let api = dir.join("api.token");
        std::fs::write(&nats, "nats-secret-123456").unwrap();
        std::fs::write(&api, "nats-secret-123456").unwrap();
        for p in [&nats, &api] { std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600)).unwrap(); }
        assert_eq!(Config::credential_file(&nats).unwrap(), "nats-secret-123456");
        std::fs::set_permissions(&nats, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Config::credential_file(&nats).is_err());
        std::fs::set_permissions(&nats, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("link.token");
        std::os::unix::fs::symlink(&nats, &link).unwrap();
        assert!(Config::credential_file(&link).is_err());
        // Same value in two distinct files must be rejected (direct Backend path).
        let mut c = Config::resolve(toml::from_str("data_dir = '/tmp/bridge-test'").unwrap(), None).unwrap();
        c.services.nats_token_file = Some(nats.clone());
        c.services.api_token_file = Some(api.clone());
        assert!(c.nats_token().is_err());
        // FIFO must be rejected by the pre-open type check, not block.
        let fifo = dir.join("fifo.token");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert!(Config::credential_file(&fifo).is_err());
        std::fs::write(&api, "api-secret-1234567").unwrap();
        std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(c.nats_token().unwrap(), "nats-secret-123456");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Explicit absolute data_dir avoids environment mutation in concurrent tests.
    fn pm_fixture(label: &str, content: &str) -> PathBuf {
        let seq = PM_TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bridge-pm-test-{}-{label}-{seq}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("bridge.toml");
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn pm_save_preserves_other_keys_comments_permissions_and_noop() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let original = "data_dir = '/tmp/bridge-test'\n[services]\nruntime_enabled = true\nnudge_enabled = true # keep comment\nnudge_enabled_extra = 'keep'\n[other]\nnudge_enabled = true\n";
        let path = pm_fixture("save", original);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(!save_nudge_at(&path, false).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original.replace("nudge_enabled = true #", "nudge_enabled = false #"));
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(metadata.mode() & 0o777, 0o640);
        assert!(!save_nudge_at(&path, false).unwrap());
        assert!(same_config_file(&metadata, &std::fs::metadata(&path).unwrap()));
        assert!(save_nudge_at(&path, true).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn pm_save_rejects_invalid_or_unmanaged_unchanged() {
        for (i, content) in [
            "data_dir = '/tmp/bridge-test'\n[services]\nruntime_enabled = false\nnudge_enabled = false",
            "data_dir = '/tmp/bridge-test'\n[services]\nruntime_enabled = true",
            "data_dir = '/tmp/bridge-test'\n[services]\nruntime_enabled = true\nnudge_enabled = 'false'",
            "bad = [",
        ].into_iter().enumerate() {
            let path = pm_fixture(&format!("invalid-{i}"), content);
            assert!(save_nudge_at(&path, true).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn pm_save_refuses_locked_config_without_changes() {
        let content = "data_dir = '/tmp/bridge-test'\n[services]\nruntime_enabled = true\nnudge_enabled = true\n";
        let path = pm_fixture("lock", content);
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        file.try_lock().unwrap();
        assert!(save_nudge_at(&path, false).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        drop(file);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
