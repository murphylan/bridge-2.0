use bridge_backend::api::{router, ApiState};
use bridge_backend::channel::Channel;
use bridge_backend::config::Config;
use bridge_backend::factory::Factory;
use bridge_backend::gpt_adapter::GptAdapter;
use bridge_backend::heartbeat::Heartbeat;
use bridge_backend::muse_adapter::MuseAdapter;
use bridge_backend::runtime;
use std::process::ExitCode;
use std::time::Duration;
#[tokio::main]
async fn main() -> ExitCode {
    let c = match Config::load_effective()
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
    let h = match Heartbeat::start(Duration::from_secs(c.heartbeat_secs)) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    println!("bridge-backend api={} web={}", c.api_port, c.web_port);
    let lock_path = if std::env::var("BRIDGE_RUNTIME").as_deref() == Ok("1") {
        "/tmp/bridge2.lock".to_string()
    } else {
        std::env::var("BRIDGE_LOCK_FILE").unwrap_or_else(|_| "/tmp/bridge2.lock".into())
    };
    let lock_file = std::fs::File::create(&lock_path).expect("lock");
    if lock_file.try_lock().is_err() {
        eprintln!("already running");
        return ExitCode::FAILURE;
    }
    std::mem::forget(lock_file);
    bridge_backend::collaboration::load(&c.data_dir);
    let runtime_token = tokio_util::sync::CancellationToken::new();
    let hb = std::sync::Arc::new(h);
    // Task API: same backend, loopback only; failure is degraded,
    // communication runtime below stays independent.
    let telemetry = bridge_backend::telemetry::Telemetry::new();
    bridge_backend::telemetry::init(telemetry.clone());
    let factory =
        match tokio::time::timeout(Duration::from_secs(5), Factory::open(&c.data_dir)).await {
            Ok(Ok(f)) => Some(f),
            Ok(Err(_)) => {
                eprintln!("task api degraded: factory open failed");
                telemetry.alert("degraded:factory", Some("factory_open_failed"));
                None
            }
            Err(_) => {
                eprintln!("task api degraded: factory open timed out");
                telemetry.alert("degraded:factory", Some("factory_open_timeout"));
                None
            }
        };
    let shell = std::sync::Arc::new(
        bridge_backend::executor::ShellService::with_token(runtime_token.clone()),
    );
    if let Some(f) = &factory {
        match f.recover_shell_executions().await {
            Ok(n) if n > 0 => {
                eprintln!("shell executions recovered as unknown: {n}")
            }
            Ok(_) => {}
            Err(_) => {
                eprintln!("shell execution recovery failed, shell closed");
                telemetry.alert("degraded:shell", Some("shell_recovery_failed"));
                shell.close();
            }
        }
    }
    let runtime = std::sync::Arc::new(runtime::Runtime::new());
    if let Some(f) = &factory {
        runtime.set_factory(f.clone());
    }
    let channel_slot: std::sync::Arc<
        std::sync::RwLock<Option<std::sync::Arc<Channel>>>,
    > = Default::default();
    let api_state = ApiState {
        telemetry: Some(telemetry.clone()),
        heartbeat: Some(hb.clone()),
        heartbeat_secs: c.heartbeat_secs,
        system: Some(std::sync::Arc::new(
            bridge_backend::system::SystemSampler::new(),
        )),

        factory: factory.clone(),
        channel: channel_slot.clone(),
        runtime: Some(runtime.clone()),
        shell: shell.clone(),
        token: std::env::var("BRIDGE_API_TOKEN")
            .ok()
            .filter(|s| !s.is_empty()),
    };
    let api_token = runtime_token.clone();
    let api_port = c.api_port;
    let api_telemetry = telemetry.clone();
    let api_handle = tokio::spawn(async move {
        match tokio::net::TcpListener::bind(("127.0.0.1", api_port)).await {
            Ok(listener) => {
                eprintln!("task api listening 127.0.0.1:{api_port}");
                if axum::serve(listener, router(api_state))
                    .with_graceful_shutdown(async move { api_token.cancelled().await })
                    .await
                    .is_err()
                {
                    eprintln!("task api degraded: serve failed");
                    api_telemetry.alert("degraded:api", Some("api_serve_failed"));
                }
            }
            Err(_) => {
                eprintln!("task api degraded: bind failed");
                api_telemetry.alert("degraded:api", Some("api_bind_failed"));
            }
        }
    });
    let mut runtime_handle = None;
    if std::env::var("BRIDGE_RUNTIME").as_deref() == Ok("1") {
        let pause_ok = std::env::var("PM_PAUSE_FILE")
            .map(|p| std::path::Path::new(&p).is_absolute() && std::path::Path::new(&p).is_file())
            .unwrap_or(false);
        if !pause_ok {
            eprintln!(
                "PM_PAUSE_FILE missing or invalid: GPT send will be rejected (prewrite_code=17)"
            );
        }
        // Unique Heartbeat shared by patrol + both deliver tasks.
        // NATS connect failure is degraded, retried each heartbeat;
        // execution units are created once, after connect succeeds.
        let hb = hb.clone();
        let heartbeat_ms = c.heartbeat_secs * 1000;
        let data_dir = c.data_dir.clone();
        let url = c.nats_url.clone();
        let nats_token = match c.nats_token() {
            Ok(t) if !t.trim().is_empty() => Some(t),
            _ => {
                eprintln!("runtime degraded: nats credential missing or invalid; PM/Channel not started");
                telemetry.alert("degraded:nats_credential", Some("credential_invalid"));
                None
            }
        };
        let token = runtime_token.clone();
        let rt = runtime.clone();
        let slot = channel_slot.clone();
        let rt_telemetry = telemetry.clone();
        if let Some(nats_token) = nats_token {
        runtime_handle = Some(tokio::spawn(async move {
            let gpt = std::sync::Arc::new(GptAdapter::from_env());
            let muse = std::sync::Arc::new(MuseAdapter::from_env());
            let mut channel_alerted = false;
            loop {
                let connected = tokio::select! {
                    _ = token.cancelled() => break,
                    result = Channel::connect(&url, &nats_token) => result.map_err(|_| "channel connect failed".to_string()),
                };
                match connected {
                    Ok(ch) => {
                        if channel_alerted {
                            rt_telemetry.alert("degraded:channel", None);
                            channel_alerted = false;
                        }
                        let ch = std::sync::Arc::new(ch);
                        *slot.write().expect("channel slot") = Some(ch.clone());
                        rt.run_ticks(&hb, &gpt, &muse, &ch, 0, heartbeat_ms, token, data_dir)
                            .await;
                        break;
                    }
                    Err(_) => {
                        if !channel_alerted {
                            eprintln!("runtime degraded: channel connect failed");
                            rt_telemetry
                                .alert("degraded:channel", Some("channel_connect_failed"));
                            channel_alerted = true;
                        }
                        tokio::select! {
                            _ = token.cancelled() => break,
                            _ = tokio::time::sleep(Duration::from_millis(heartbeat_ms)) => {}
                        }
                    }
                }
            }
        }));
        }
    }
    let stopped_by_signal = tokio::select! {
        signal = term.recv() => signal.is_some(),
        signal = interrupt.recv() => signal.is_some(),
    };
    runtime_token.cancel();
    match tokio::time::timeout(Duration::from_secs(10), api_handle).await {
        Err(_) => eprintln!("shutdown degraded: api join timed out"),
        Ok(Err(_)) => eprintln!("shutdown degraded: api join failed"),
        Ok(Ok(())) => {}
    }
    // In-flight shell executions are killed via the shared token;
    // give them a bounded window to land results before DB close.
    shell.drain(Duration::from_secs(10)).await;
    if let Some(f) = &factory {
        f.close().await;
    }
    if let Some(handle) = runtime_handle {
        // Cancel new ticks; run_ticks joins its four child tasks
        // after in-flight bounded sends actually exit.
        match tokio::time::timeout(Duration::from_secs(45), handle).await {
            Err(_) => eprintln!("shutdown degraded: runtime join timed out"),
            Ok(Err(_)) => eprintln!("shutdown degraded: runtime join failed"),
            Ok(Ok(())) => {}
        }
    }
    let shutdown = match std::sync::Arc::try_unwrap(hb) {
        Ok(mut h) => h.shutdown().await,
        Err(_) => Ok(()),
    };
    match shutdown {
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
