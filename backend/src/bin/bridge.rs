use bridge_backend::config::Config;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::thread;
use std::time::Duration;
fn pid_file(c: &Config) -> PathBuf {
    c.data_dir.join("bridge.pid")
}
fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
fn owned(pid: u32) -> bool {
    if !alive(pid) {
        return false;
    }
    Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout).trim()
                == env::current_exe()
                    .map(|p| {
                        p.with_file_name("bridge-backend")
                            .to_string_lossy()
                            .to_string()
                    })
                    .unwrap_or_default()
        })
        .unwrap_or(false)
}
fn running(c: &Config) -> Option<u32> {
    let p: u32 = fs::read_to_string(pid_file(c)).ok()?.trim().parse().ok()?;
    if owned(p) {
        Some(p)
    } else {
        None
    }
}
fn start(c: &Config) -> ExitCode {
    if let Some(p) = running(c) {
        println!("already running pid={p}");
        return ExitCode::SUCCESS;
    }
    if let Err(e) = fs::create_dir_all(&c.data_dir) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    let exe = match env::current_exe() {
        Ok(p) => p.with_file_name("bridge-backend"),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let mut ch = match Command::new(&exe).spawn() {
        Ok(ch) => ch,
        Err(e) => {
            eprintln!("start failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    thread::sleep(Duration::from_millis(200));
    if !owned(ch.id()) {
        let _ = ch.kill();
        eprintln!("backend exited during startup");
        return ExitCode::FAILURE;
    }
    if let Err(e) = fs::write(pid_file(c), ch.id().to_string()) {
        let _ = ch.kill();
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    println!("started pid={}", ch.id());
    ExitCode::SUCCESS
}
fn stop(c: &Config) -> ExitCode {
    match running(c) {
        Some(p) => {
            if Command::new("kill")
                .arg(p.to_string())
                .status()
                .map(|s| !s.success())
                .unwrap_or(true)
            {
                eprintln!("stop failed pid={p}");
                return ExitCode::FAILURE;
            }
            for _ in 0..50 {
                if !alive(p) {
                    let _ = fs::remove_file(pid_file(c));
                    println!("stopped pid={p}");
                    return ExitCode::SUCCESS;
                }
                thread::sleep(Duration::from_millis(100))
            }
            eprintln!("stop timeout pid={p}");
            ExitCode::FAILURE
        }
        None => {
            let _ = fs::remove_file(pid_file(c));
            println!("stopped");
            ExitCode::SUCCESS
        }
    }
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
        Some("status") => {
            match running(&c) {
                Some(p) => println!("running pid={p}"),
                None => println!("stopped"),
            }
            ExitCode::SUCCESS
        }
        Some("start") => start(&c),
        Some("stop") => stop(&c),
        Some("restart") => {
            let r = stop(&c);
            if r != ExitCode::SUCCESS {
                return r;
            }
            start(&c)
        }
        _ => {
            eprintln!("usage: bridge <start|stop|restart|status|version>");
            ExitCode::FAILURE
        }
    }
}
