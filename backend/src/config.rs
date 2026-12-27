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
            &self.services.ax_bin_dir, &self.services.pm_pause_file, &self.services.api_token_file]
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
pub fn save_nudge_enabled(v:bool)->Result<bool,ConfigError>{let p=Config::effective_path()?.ok_or_else(||ConfigError::Invalid("no managed config".into()))?;let cfg=Config::load(&p)?;if cfg.services.runtime_enabled!=Some(true){return Err(ConfigError::Invalid("runtime not enabled".into()))}if cfg.services.nudge_enabled==Some(v){return Ok(v)}let s=std::fs::read_to_string(&p)?;let mut out=String::new();let mut done=false;for line in s.lines(){if line.trim_start().starts_with("nudge_enabled"){out.push_str(&format!("nudge_enabled = {}\n",v));done=true}else{out.push_str(line);out.push('\n')}}if !done{out.push_str(&format!("[services]\nnudge_enabled = {}\n",v))}let tmp=p.with_extension("toml.tmp");std::fs::write(&tmp,&out)?;Config::load(&tmp)?;std::fs::rename(&tmp,&p)?;Ok(Config::load(&p)?.services.nudge_enabled.unwrap_or(v))}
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
}
