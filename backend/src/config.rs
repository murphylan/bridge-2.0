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
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let overrides = match std::fs::read_to_string(path) {
            Ok(c) => toml::from_str(&c)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ConfigOverrides::default(),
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
        if self.heartbeat_secs == 0 {
            return Err(ConfigError::Invalid("heartbeat_secs must be > 0".into()));
        }
        Ok(())
    }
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
    fn missing_file_uses_validated_defaults() {
        let path =
            std::env::temp_dir().join(format!("bridge-config-missing-{}.toml", std::process::id()));
        assert!(!path.exists());
        match Config::defaults() {
            Ok(e) => assert_eq!(Config::load(&path).unwrap(), e),
            Err(_) => assert!(Config::load(&path).is_err()),
        }
    }
    #[test]
    fn io_error_not_default() {
        assert!(matches!(
            Config::load(&std::env::temp_dir()),
            Err(ConfigError::Io(_))
        ));
    }
}
