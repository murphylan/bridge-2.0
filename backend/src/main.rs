use bridge_backend::config::Config;use std::process::ExitCode;use std::thread;use std::time::Duration;
fn main()->ExitCode{match Config::defaults(){Ok(c)=>{println!("bridge-backend api={} web={}",c.api_port,c.web_port);loop{thread::sleep(Duration::from_secs(3600))}}Err(e)=>{eprintln!("{e}");ExitCode::FAILURE}}}
