use bridge_backend::config::Config;
use std::process::ExitCode;
fn main() -> ExitCode {
    match Config::defaults() {
        Ok(c) => {
            println!("bridge-backend api={} web={}", c.api_port, c.web_port);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
