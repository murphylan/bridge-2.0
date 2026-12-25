use serde::Deserialize;
use std::path::{Path,PathBuf};
#[derive(Debug,Clone,Deserialize,PartialEq)]
#[serde(default)]
pub struct Config{pub data_dir:PathBuf,pub api_port:u16,pub web_port:u16,pub nats_url:String,pub heartbeat_secs:u64}
impl Default for Config{fn default()->Self{Self{data_dir:PathBuf::from("~/.bridge-2.0"),api_port:18765,web_port:13200,nats_url:"nats://127.0.0.1:14222".into(),heartbeat_secs:5}}}
#[derive(Debug,thiserror::Error)]
pub enum ConfigError{#[error("read config: {0}")]Io(#[from]std::io::Error),#[error("parse config: {0}")]Parse(#[from]toml::de::Error),#[error("invalid config: {0}")]Invalid(String)}
impl Config{
 pub fn load(path:&Path)->Result<Self,ConfigError>{
  if !path.exists(){return Ok(Self::default());}
  let c:Config=toml::from_str(&std::fs::read_to_string(path)?)?;c.validate()?;Ok(c)}
 pub fn validate(&self)->Result<(),ConfigError>{
  if self.api_port==0||self.web_port==0||self.api_port==self.web_port{return Err(ConfigError::Invalid("ports must be nonzero and distinct".into()));}
  if !self.nats_url.starts_with("nats://"){return Err(ConfigError::Invalid("nats_url must start with nats://".into()));}
  if self.heartbeat_secs==0{return Err(ConfigError::Invalid("heartbeat_secs must be > 0".into()));}
  Ok(())}
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn defaults_valid(){Config::default().validate().unwrap();}
 #[test]fn missing_file_defaults(){assert_eq!(Config::load(Path::new("/no/such.toml")).unwrap(),Config::default());}
 #[test]fn parse_and_reject_bad(){
  let c:Config=toml::from_str("api_port=1\nweb_port=1").unwrap();assert!(c.validate().is_err());
  let c:Config=toml::from_str("api_port=9000").unwrap();assert_eq!(c.api_port,9000);c.validate().unwrap();}}
