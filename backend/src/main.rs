use bridge_backend::config::Config;
use bridge_backend::heartbeat::Heartbeat;
use std::process::ExitCode;
use std::time::Duration;
#[tokio::main]
async fn main() -> ExitCode {
    let c = match std::env::var_os("BRIDGE_CONFIG")
        .map(|p| Config::load(&std::path::PathBuf::from(p)))
        .unwrap_or_else(Config::defaults)
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    println!("bridge-backend api={} web={}", c.api_port, c.web_port);
    let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let mut h = match Heartbeat::start(Duration::from_secs(c.heartbeat_secs)) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    tokio::select! {_ = term.recv()=>{},_ = tokio::signal::ctrl_c()=>{}}
    match h.shutdown().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
