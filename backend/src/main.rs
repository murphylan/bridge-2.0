use bridge_backend::channel::Channel;
use bridge_backend::config::Config;
use bridge_backend::gpt_adapter::GptAdapter;
use bridge_backend::heartbeat::Heartbeat;
use bridge_backend::muse_adapter::MuseAdapter;
use bridge_backend::runtime;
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
    let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let mut interrupt =
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()) {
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
    println!("bridge-backend api={} web={}", c.api_port, c.web_port);
    let lock_file = std::fs::File::create("/tmp/bridge2.lock").expect("lock");
    if lock_file.try_lock().is_err() {
        eprintln!("already running");
        return ExitCode::FAILURE;
    }
    std::mem::forget(lock_file);
    if std::env::var("BRIDGE_RUNTIME").as_deref() == Ok("1") {
        let pause_ok = std::env::var("PM_PAUSE_FILE")
            .map(|p| std::path::Path::new(&p).is_absolute() && std::path::Path::new(&p).exists())
            .unwrap_or(false);
        if !pause_ok {
            eprintln!(
                "PM_PAUSE_FILE missing or invalid: GPT send will be rejected (prewrite_code=17)"
            );
        }
        if let Ok(ch) = Channel::connect(&c.nats_url).await {
            let gpt = GptAdapter::from_env();
            let muse = MuseAdapter::from_env();
            tokio::spawn(async move {
                let hb2 = Heartbeat::start(Duration::from_secs(5)).expect("hb");
                let mut rt = runtime::Runtime::new();
                loop {
                    rt.run_ticks(&hb2, &gpt, &muse, &ch, 1).await;
                    let _ = rt.deliver_one(&ch, "gpt", &gpt, &muse).await;
                    let _ = rt.deliver_one(&ch, "muse", &gpt, &muse).await;
                }
            });
        } else {
            eprintln!("runtime channel connect failed url={}", c.nats_url);
        }
    }
    let stopped_by_signal = tokio::select! {
        signal = term.recv() => signal.is_some(),
        signal = interrupt.recv() => signal.is_some(),
    };
    match h.shutdown().await {
        Ok(()) if stopped_by_signal => ExitCode::SUCCESS,
        Ok(()) => {
            eprintln!("signal listener closed");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
