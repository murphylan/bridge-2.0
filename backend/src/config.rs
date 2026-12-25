use serde::Deserialize;
use std::path::{Path,PathBuf};
#[derive(Debug,Clone,Deserialize,PartialEq)]
#[serde(default)]
pub struct Config{pub data_dir:PathBuf,pub api_port:u16,pub web_port:u16,pub nats_url:String,pub heartbeat_secs:u64}
impl Default for Config{fn default()->Self{let home=std::env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute()).unwrap_or_else(||PathBuf::from("/nonexistent"));Self{data_dir:home.join(".bridge-2.0"),api_port:18765,web_port:13200,nats_url:"nats://127.0.0.1:14222".into(),heartbeat_secs:5}}}
#[derive(Debug,thiserror::Error)]
pub enum ConfigError{#[error("read config: {0}")]Io(#[from]std::io::Error),#[error("parse config: {0}")]Parse(#[from]toml::de::Error),#[error("invalid config: {0}")]Invalid(String)}
impl Config{
 pub fn load(path:&Path)->Result<Self,ConfigError>{
  match std::fs::read_to_string(path){
   Ok(s)=>{let c:Config=toml::from_str(&s)?;c.validate()?;Ok(c)}
   Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(Self::default()),
   Err(e)=>Err(e.into())}}
 pub fn validate_home(&self)->Result<(),ConfigError>{if !self.data_dir.is_absolute()||self.data_dir.starts_with("/nonexistent"){return Err(ConfigError::Invalid("HOME must be set to an absolute path".into()));}Ok(())}
 pub fn validate(&self)->Result<(),ConfigError>{
  if self.api_port==0||self.web_port==0||self.api_port==self.web_port{return Err(ConfigError::Invalid("ports must be nonzero and distinct".into()));}
  if !self.nats_url.starts_with("nats://"){return Err(ConfigError::Invalid("nats_url must start with nats://".into()));}
  if self.heartbeat_secs==0{return Err(ConfigError::Invalid("heartbeat_secs must be > 0".into()));}
  Ok(())}
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn defaults_valid(){let c=Config::default();c.validate().unwrap();assert!(c.data_dir.ends_with(".bridge-2.0"));assert!(!c.data_dir.to_string_lossy().starts_with('~'));}
 #[test]fn missing_file_defaults(){assert_eq!(Config::load(Path::new("/no/such.toml")).unwrap(),Config::default());}
 #[test]fn io_error_not_default(){assert!(Config::load(Path::new("/tmp")).is_err());}
 #[test]fn parse_and_reject_bad(){
  let c:Config=toml::from_str("api_port=1\nweb_port=1").unwrap();assert!(c.validate().is_err());
  let c:Config=toml::from_str("api_port=9000").unwrap();assert_eq!(c.api_port,9000);c.validate().unwrap();}}
