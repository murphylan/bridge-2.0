use bridge_backend::config::Config;
use std::env;
use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::Duration;
#[derive(Clone)]
struct Svc {
    name: &'static str,
    file: &'static str,
    port: u16,
}
fn svcs(c: &Config) -> Vec<Svc> {
    let np = c
        .nats_url
        .rsplit(':')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(14222);
    vec![
        Svc {
            name: "nats",
            file: "nats.pid",
            port: np,
        },
        Svc {
            name: "backend",
            file: "bridge.pid",
            port: c.api_port,
        },
        Svc {
            name: "web",
            file: "web.pid",
            port: c.web_port,
        },
    ]
}
fn alive(p: u32) -> bool {
    Command::new("kill")
        .args(["-0", &p.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
fn listening(port: u16) -> bool {
    TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_millis(300),
    )
    .is_ok()
}
#[derive(PartialEq, Debug)]
enum St {
    Running(u32),
    Stopped,
    Unmanaged,
    Unknown,
}
fn state(c: &Config, s: &Svc) -> St {
    let path = c.data_dir.join(s.file);
    match fs::read_to_string(&path) {
        Ok(t) => {
            let v: Result<serde_json::Value, _> = serde_json::from_str(&t);
            match v {
                Ok(v) => {
                    let pid = v["pid"].as_u64().unwrap_or(0) as u32; let exe_ok=v["exe"].as_str().map(|e|!e.is_empty()&&Command::new("ps").args(["-p",&pid.to_string(),"-o","command="]).output().map(|o|String::from_utf8_lossy(&o.stdout).contains(e)).unwrap_or(false)).unwrap_or(false); let id_ok=exe_ok&&v["role"].as_str()==Some(s.name)&&v["port"].as_u64()==Some(s.port as u64);
                    if pid > 0 && alive(pid) && id_ok && listening(s.port) {
                        St::Running(pid)
                    } else if listening(s.port) {
                        St::Unmanaged
                    } else {
                        St::Stopped
                    }
                }
                Err(_) => {
                    if listening(s.port) {
                        St::Unmanaged
                    } else {
                        St::Unknown
                    }
                }
            }
        }
        Err(_) => {
            if listening(s.port) {
                St::Unmanaged
            } else {
                St::Stopped
            }
        }
    }
}
fn status(c: &Config) -> ExitCode {
    let mut all = true;
    for s in svcs(c) {
        let st = state(c, &s);
        match &st {
            St::Running(p) => println!("{} running pid={} port={}", s.name, p, s.port),
            St::Stopped => {
                all = false;
                println!("{} stopped port={}", s.name, s.port)
            }
            St::Unmanaged => {
                all = false;
                println!(
                    "{} unmanaged port={} (listener without trusted record)",
                    s.name, s.port
                )
            }
            St::Unknown => {
                all = false;
                println!("{} unknown port={}", s.name, s.port)
            }
        }
    }
    println!("{}", if all { "running" } else { "degraded" });
    ExitCode::SUCCESS
}
fn record(c: &Config, s: &Svc, pid: u32, exe: &str) {
    let _ = fs::create_dir_all(&c.data_dir);
    let _ = fs::write(
        c.data_dir.join(s.file),
        serde_json::json!({"pid":pid,"exe":exe,"role":s.name,"port":s.port}).to_string(),
    );
}
fn wait_port(port: u16) -> bool {
    for _ in 0..100 {
        if listening(port) {
            return true;
        }
        thread::sleep(Duration::from_millis(200))
    }
    false
}
fn spawn_logged(cmd: &mut Command, log: &PathBuf) -> Option<u32> {
    let f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .ok()?;
    let f2 = f.try_clone().ok()?;
    cmd.stdin(Stdio::null()).stdout(f).stderr(f2);
    cmd.spawn().ok().map(|ch| ch.id())
}
fn cmd_lock(c:&Config)->Option<PathBuf>{let _=fs::create_dir_all(&c.data_dir);let p=c.data_dir.join("cli.lock");match fs::OpenOptions::new().write(true).create_new(true).open(&p){Ok(_)=>Some(p),Err(_)=>None}}
fn start(c: &Config) -> ExitCode { let _lock=match cmd_lock(c){Some(p)=>p,None=>{eprintln!("another CLI command running");return ExitCode::FAILURE}}; let r=start_inner(c); let _=fs::remove_file(&_lock); r }
fn start_inner(c: &Config) -> ExitCode { if c.services.nats_bin.is_none()||c.services.node_bin.is_none()||c.services.web_dir.is_none(){eprintln!("services config incomplete");return ExitCode::FAILURE}
    for s in svcs(c) {
        match state(c, &s) {
            St::Unmanaged | St::Unknown => {
                eprintln!("{} unmanaged/unknown, refusing start", s.name);
                return ExitCode::FAILURE;
            }
            _ => {}
        }
    }
    let sv = &c.services;
    let token = env::var("BRIDGE_API_TOKEN")
        .ok()
        .or_else(|| {
            sv.api_token_file
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .map(|t| t.trim().to_string())
        })
        .unwrap_or_default();
    let list = svcs(c);
    if state(c, &list[0]) == St::Stopped {
        let bin = match &sv.nats_bin {
            Some(b) => b.clone(),
            None => {
                eprintln!("services.nats_bin required");
                return ExitCode::FAILURE;
            }
        };
        let store = sv
            .nats_store_dir
            .clone()
            .unwrap_or_else(|| c.data_dir.join("nats"));
        let mut cmd = Command::new(&bin);
        cmd.args([
            "-js",
            "-a",
            "127.0.0.1",
            "-p",
            &list[0].port.to_string(),
            "-sd",
            &store.to_string_lossy(),
        ]);
        match spawn_logged(&mut cmd, &c.data_dir.join("nats.log")) {
            Some(pid) => {
                record(c, &list[0], pid, &bin.to_string_lossy());
                if !wait_port(list[0].port) {
                    eprintln!("nats not ready");
                    return ExitCode::FAILURE;
                }
            }
            None => {
                eprintln!("nats start failed");
                return ExitCode::FAILURE;
            }
        }
    }
    if state(c, &list[1]) == St::Stopped {
        let exe = env::current_exe()
            .map(|p| p.with_file_name("bridge-backend"))
            .unwrap_or_default();
        let mut cmd = Command::new(&exe);
        cmd.env(
            "BRIDGE_RUNTIME",
            if sv.runtime_enabled.unwrap_or(false) {
                "1"
            } else {
                "0"
            },
        )
        .env(
            "BRIDGE_PM_NUDGE",
            if sv.nudge_enabled.unwrap_or(false) {
                "1"
            } else {
                "0"
            },
        )
        .env("BRIDGE_API_TOKEN", &token); if !sv.runtime_enabled.unwrap_or(false) { cmd.env("BRIDGE_LOCK_FILE", c.data_dir.join("sender.lock")); }
        if let Some(p) = env::var_os("BRIDGE_CONFIG") {
            cmd.env("BRIDGE_CONFIG", p);
        }
        if let Some(v) = &sv.state_file {
            cmd.env("BRIDGE_STATE_FILE", v.as_os_str());
        }
        if let Some(v) = &sv.ax_bin_dir {
            cmd.env("BRIDGE_AX_BIN_DIR", v.as_os_str());
        }
        if let Some(v) = &sv.gpt_bundle_id {
            cmd.env("BRIDGE_GPT_BUNDLE_ID", v);
        }
        if let Some(v) = &sv.muse_cli_cmd {
            cmd.env("BRIDGE_MUSE_CLI_CMD", v);
        }
        if let Some(v) = &sv.muse_session_id {
            cmd.env("BRIDGE_MUSE_CLI_SESSION_ID", v);
        }
        if let Some(v) = &sv.pm_pause_file {
            cmd.env("PM_PAUSE_FILE", v.as_os_str());
        }
        match spawn_logged(&mut cmd, &c.data_dir.join("backend.log")) {
            Some(pid) => {
                record(c, &list[1], pid, &exe.to_string_lossy());
                if !wait_port(list[1].port) {
                    eprintln!("backend not ready");
                    return ExitCode::FAILURE;
                }
            }
            None => {
                eprintln!("backend start failed");
                return ExitCode::FAILURE;
            }
        }
    }
    if state(c, &list[2]) == St::Stopped {
        let (node, web) = match (&sv.node_bin, &sv.web_dir) {
            (Some(n), Some(w)) => (n.clone(), w.clone()),
            _ => {
                eprintln!("services.node_bin/web_dir required");
                return ExitCode::FAILURE;
            }
        };
        let mut cmd = Command::new(&node);
        cmd.current_dir(&web)
            .args([
                web.join("node_modules/next/dist/bin/next")
                    .to_string_lossy()
                    .as_ref(),
                "start",
                "-H",
                "127.0.0.1",
                "-p",
                &list[2].port.to_string(),
            ])
            .env("BRIDGE_API_TOKEN", &token)
            .env("BRIDGE_API_PORT", c.api_port.to_string());
        match spawn_logged(&mut cmd, &c.data_dir.join("web.log")) {
            Some(pid) => {
                record(c, &list[2], pid, &node.to_string_lossy());
                if !wait_port(list[2].port) {
                    eprintln!("web not ready");
                    return ExitCode::FAILURE;
                }
            }
            None => {
                eprintln!("web start failed");
                return ExitCode::FAILURE;
            }
        }
    }
    status(c)
}
fn stop(c: &Config) -> ExitCode { let _lock=match cmd_lock(c){Some(p)=>p,None=>{eprintln!("another CLI command running");return ExitCode::FAILURE}}; let r=stop_inner(c); let _=fs::remove_file(&_lock); r }
fn stop_inner(c: &Config) -> ExitCode {
    let list = svcs(c);
    for s in &list {
        if matches!(state(c, s), St::Unmanaged | St::Unknown) {
            eprintln!("{} unmanaged/unknown, refusing stop", s.name);
            return ExitCode::FAILURE;
        }
    }
    for s in list.iter().rev() {
        if let St::Running(pid) = state(c, s) {
            let _ = Command::new("kill").arg(pid.to_string()).status();
            for _ in 0..650 {
                if !alive(pid) {
                    break;
                }
                thread::sleep(Duration::from_millis(100))
            }
            if alive(pid) {
                eprintln!("{} stop timeout", s.name);
                return ExitCode::FAILURE;
            }
            let _ = fs::remove_file(c.data_dir.join(s.file));
            println!("{} stopped pid={}", s.name, pid)
        }
    }
    ExitCode::SUCCESS
}
fn main() -> ExitCode {
    let a: Vec<String> = env::args().skip(1).collect();
    let cmd = a.first().map(|s| s.as_str());
    if cmd == Some("version") {
        println!("bridge {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let c = match env::var_os("BRIDGE_CONFIG") {
        Some(p) => Config::load(&PathBuf::from(p)),
        None => Config::defaults(),
    };
    let c = match c {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match cmd {
        Some("status") => status(&c),
        Some("start") => start(&c),
        Some("stop") => stop(&c),
        Some("restart") => {
            let r = stop(&c);
            if r != ExitCode::SUCCESS {
                r
            } else {
                start(&c)
            }
        }
        _ => {
            eprintln!("usage: bridge <start|stop|restart|status|version>");
            ExitCode::FAILURE
        }
    }
}
