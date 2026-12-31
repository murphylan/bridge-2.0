use bridge_backend::config::Config;
use bridge_backend::factory::Factory;
use bridge_backend::channel::Channel;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::TcpStream;
use std::os::unix::{fs::{OpenOptionsExt, PermissionsExt}, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessStatus, System};

type R<T> = Result<T, String>;
#[derive(Clone)]
struct Svc {
    name: &'static str,
    file: &'static str,
    port: u16,
}
fn svcs(c: &Config) -> R<[Svc; 3]> {
    Ok([
        Svc { name: "nats", file: "nats.pid", port: c.managed_nats_port().map_err(|e| e.to_string())? },
        Svc { name: "backend", file: "bridge.pid", port: c.api_port },
        Svc { name: "web", file: "web.pid", port: c.web_port },
    ])
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Identity { pid: u32, exe: PathBuf, started: u64 }
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Record { role: String, port: u16, config_stamp: u64, root: Identity, listener: Option<Identity> }
#[derive(Debug, PartialEq, Eq)]
enum St { Running(Record), Stopped, Unmanaged, Unknown }
fn proc_identity(system: &System, pid: u32) -> R<Option<Identity>> {
    if pid == 0 || pid > i32::MAX as u32 { return Err("invalid pid".into()); }
    let Some(p) = system.process(Pid::from_u32(pid)) else { return Ok(None); };
    if p.status() == ProcessStatus::Zombie { return Ok(None); }
    let exe = p.exe().ok_or("process executable unavailable")?;
    let exe = fs::canonicalize(exe).map_err(|_| "process executable unavailable")?;
    let started = p.start_time();
    if started == 0 { return Err("process start time unavailable".into()); }
    Ok(Some(Identity { pid, exe, started }))
}
fn identity(pid: u32) -> R<Option<Identity>> { proc_identity(&System::new_all(), pid) }
fn owned(id: &Identity) -> R<bool> {
    Ok(identity(id.pid)?.as_ref() == Some(id))
}
fn listening(port: u16) -> bool {
    TcpStream::connect_timeout(&std::net::SocketAddr::from(([127u8,0,0,1],port)), Duration::from_millis(250)).is_ok()
}
fn listener_pid(port: u16) -> R<Option<u32>> {
    let result = Command::new("/usr/sbin/lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fp"])
        .output().map_err(|_| "lsof unavailable")?;
    let output = String::from_utf8(result.stdout).map_err(|_| "invalid lsof result")?;
    let mut pids = Vec::new();
    for line in output.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            let pid = pid.parse::<u32>().map_err(|_| "invalid listener pid")?;
            if !pids.contains(&pid) { pids.push(pid); }
        }
    }
    match pids.as_slice() {
        [pid] if result.status.success() => Ok(Some(*pid)),
        [] if (result.status.success() || result.status.code() == Some(1)) && result.stderr.is_empty() && !listening(port) => Ok(None),
        _ => Err("listener ownership unavailable or ambiguous".into()),
    }
}
// Next may rewrite argv/process title. Only OS executable/start identity is trusted.
// If it really creates a listener child, prove live ancestry before recording it.
fn listener_identity(s: &Svc, root: &Identity) -> R<Option<Identity>> {
    let Some(pid) = listener_pid(s.port)? else { return Ok(None); };
    let sys = System::new_all();
    if proc_identity(&sys, root.pid)?.as_ref() != Some(root) { return Err("root identity changed".into()); }
    let id = proc_identity(&sys, pid)?.ok_or("listener exited")?;
    if id.exe != root.exe { return Err("listener executable mismatch".into()); }
    if pid != root.pid {
        if s.name != "web" { return Err("listener pid mismatch".into()); }
        let mut current = Pid::from_u32(pid);
        let mut found = false;
        for _ in 0..32 {
            let Some(parent) = sys.process(current).and_then(|p| p.parent()) else { break; };
            if parent.as_u32() == root.pid { found = true; break; }
            if parent == current { break; }
            current = parent;
        }
        if !found || id.started < root.started { return Err("web listener is not a child of the launched process".into()); }
    }
    Ok(Some(id))
}
fn sender_lock_path(c: &Config) -> PathBuf {
    if c.services.runtime_enabled == Some(false) {
        env::var_os("BRIDGE_LOCK_FILE").map(PathBuf::from).unwrap_or_else(|| c.data_dir.join("sender.lock"))
    } else { PathBuf::from("/tmp/bridge2.lock") }
}
fn sender_locked(c: &Config, s: &Svc) -> R<bool> {
    if s.name != "backend" { return Ok(false); }
    match OpenOptions::new().read(true).write(true).open(sender_lock_path(c)) {
        Ok(f) => Ok(f.try_lock().is_err()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("sender lock cannot be inspected".into()),
    }
}
fn unrecorded(c: &Config, s: &Svc) -> St {
    match (listener_pid(s.port), sender_locked(c, s)) {
        (Ok(Some(_)), _) | (_, Ok(true)) => St::Unmanaged,
        (Ok(None), Ok(false)) => St::Stopped,
        _ => St::Unknown,
    }
}
fn expected_exe(c: &Config, s: &Svc) -> Option<PathBuf> {
    let p = match s.name {
        "nats" => c.services.nats_bin.clone()?,
        "backend" => env::current_exe().ok()?.with_file_name("bridge-backend"),
        "web" => c.services.node_bin.clone()?,
        _ => return None,
    };
    fs::canonicalize(p).ok()
}
fn stamp_of(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64,|h,b|(h^u64::from(*b)).wrapping_mul(0x100000001b3))
}
fn config_stamp() -> R<u64> {
    let path=Config::effective_path().map_err(|e|e.to_string())?.ok_or("bridge.toml required to verify recorded ownership")?;
    let bytes=fs::read(path).map_err(|_|"config unavailable")?;
    Ok(stamp_of(&bytes))
}
// Saved nudge toggle only: if the raw stamp differs, replace
// exactly the boolean bytes located via ImDocument span, keeping
// every other byte (comments/formatting) untouched. Missing,
// non-bool or invalid config never passes this fallback.
fn stamp_matches_text(recorded: u64, text: &str) -> bool {
    if stamp_of(text.as_bytes()) == recorded { return true; }
    let Ok(doc) = text.parse::<toml_edit::ImDocument<String>>() else { return false };
    let Some(item) = doc.get("services").and_then(|v| v.as_table_like())
        .and_then(|t| t.get("nudge_enabled")) else { return false };
    let Some(cur) = item.as_bool() else { return false };
    let Some(span) = item.as_value().and_then(|v| v.span()) else { return false };
    let mut flipped = String::with_capacity(text.len());
    flipped.push_str(&text[..span.start]);
    flipped.push_str(if cur { "false" } else { "true" });
    flipped.push_str(&text[span.end..]);
    stamp_of(flipped.as_bytes()) == recorded
}
fn stamp_matches(recorded: u64) -> bool {
    let Ok(Some(path)) = Config::effective_path() else { return false };
    let Ok(text) = fs::read_to_string(path) else { return false };
    stamp_matches_text(recorded, &text)
}
fn state(c: &Config, s: &Svc) -> St {
    let text = match fs::read_to_string(c.data_dir.join(s.file)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return unrecorded(c, s),
        Err(_) => return St::Unknown,
    };
    let Ok(r) = serde_json::from_str::<Record>(&text) else { return St::Unknown; };
    if r.role != s.name || r.port != s.port || r.root.pid == 0 || r.root.started == 0 ||
        expected_exe(c, s).as_ref() != Some(&r.root.exe) || !stamp_matches(r.config_stamp) { return St::Unknown; }
    match identity(r.root.pid) {
        Ok(Some(id)) if id == r.root => {
            match listener_identity(s, &r.root) {
                Ok(Some(who)) if r.listener.as_ref() == Some(&who) => St::Running(r),
                // A known live process without a listening socket is degraded,
                // not stopped. Its original recorded identity remains valid.
                Ok(None) => match r.listener.as_ref() {
                    Some(l) if l.pid != r.root.pid => match identity(l.pid) {
                        Ok(None) => St::Running(r),
                        Ok(Some(id)) if id == *l => St::Running(r),
                        _ => St::Unknown,
                    },
                    _ => St::Running(r),
                },
                _ => St::Unknown,
            }
        }
        Ok(None) => {
            if let Some(l) = &r.listener {
                if l.pid != r.root.pid && !matches!(identity(l.pid), Ok(None)) { return St::Unknown; }
            }
            unrecorded(c, s)
        }
        _ => St::Unknown,
    }
}
fn atomic_record(c: &Config, s: &Svc, r: &Record) -> R<()> {
    let path = c.data_dir.join(s.file);
    let tmp = c.data_dir.join(format!(".{}.{}.tmp", s.file, std::process::id()));
    let created = std::cell::Cell::new(false);
    let result = (|| -> R<()> {
        let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e| e.to_string())?;
        created.set(true);
        serde_json::to_writer(&mut f, r).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() && created.get() { let _ = fs::remove_file(&tmp); }
    result
}
fn read_token(c: &Config) -> R<String> {
    let token = match env::var("BRIDGE_API_TOKEN") {
        Ok(v) => v,
        Err(_) => {
            let p = c.services.api_token_file.as_ref().ok_or("API token source required")?;
            Config::credential_file(p).map_err(|_| "API token file must be private and owned by the effective user".to_string())?
        }
    };
    let t = token.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\') {
        return Err("API token missing or invalid".into());
    }
    Ok(t.to_string())
}
fn http_get(port: u16, path: &str, token: Option<&str>) -> R<Vec<u8>> {
    let mut cmd = Command::new("curl");
    cmd.arg("-q").args(["--silent","--fail","--noproxy","*","--max-time","4","--write-out","\n%{http_code}","--config","-"])
        .arg(format!("http://127.0.0.1:{port}{path}"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "curl unavailable")?;
    if let Some(t) = token {
        if let Some(mut input) = child.stdin.take() {
            writeln!(input, "header = \"Authorization: Bearer {t}\"").map_err(|_| "HTTP request setup failed")?;
        }
    }
    let out = child.wait_with_output().map_err(|_| "HTTP request failed")?;
    if !out.status.success() { return Err("HTTP readiness failed".into()); }
    let mut bytes=out.stdout;
    if !bytes.ends_with(b"\n200"){return Err("HTTP readiness did not return 200".into());}
    bytes.truncate(bytes.len()-4);
    Ok(bytes)
}
fn nats_ready(c: &Config) -> bool {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return false; };
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(4), async {
            let tok = c.nats_token().ok()?;
            let client = async_nats::ConnectOptions::with_token(tok).connect(c.nats_url.as_str()).await.ok()?;
            if !client.server_info().auth_required { return None; }
            let msg = client.request("$JS.API.INFO", Vec::<u8>::new().into()).await.ok()?;
            let v: serde_json::Value = serde_json::from_slice(&msg.payload).ok()?;
            (v.get("error").is_none() && v.get("memory").is_some() && v.get("storage").is_some()).then_some(())
        }).await.ok().flatten().is_some()
    })
}
fn snapshot_pid(body: &[u8]) -> Option<u32> {
    let j: serde_json::Value = serde_json::from_slice(body).ok()?;
    u32::try_from(j.get("pid")?.as_u64()?).ok()
}
fn ready(c: &Config, s: &Svc, r: &Record, token: &str) -> bool {
    let Ok(Some(id)) = listener_identity(s, &r.root) else { return false; };
    if r.listener.as_ref() != Some(&id) { return false; }
    match s.name {
        "nats" => nats_ready(c),
        "backend" => http_get(s.port,"/api/v1/factory/snapshot",Some(token)).ok().is_some_and(|b| {
            let mode=serde_json::from_slice::<serde_json::Value>(&b).ok();
            snapshot_pid(&b)==Some(r.root.pid) && mode.as_ref().and_then(|v|v["communication"]["state"].as_str())
                .is_some_and(|state| (state=="off")==!c.services.runtime_enabled.unwrap_or(false))
        }),
        "web" => {
            http_get(s.port,"/factory",None).is_ok() &&
            http_get(s.port,"/api/factory/snapshot",None).ok().and_then(|b| snapshot_pid(&b))
                .is_some_and(|pid| matches!(state(c, &Svc{name:"backend",file:"bridge.pid",port:c.api_port}), St::Running(r) if r.root.pid == pid))
        }
        _ => false,
    }
}
fn status(c: &Config) -> ExitCode {
    let list = match svcs(c) { Ok(s) => s, Err(e) => { eprintln!("{e}"); return ExitCode::FAILURE; } };
    let token = read_token(c).ok();
    let mut all = true;
    for s in list {
        match state(c,&s) {
            St::Running(r) => {
                let ok = if s.name=="nats" { ready(c,&s,&r,"") } else { token.as_deref().is_some_and(|t| ready(c,&s,&r,t)) };
                println!("{} {} pid={} port={}",s.name,if ok {"running"} else {"degraded"},r.root.pid,s.port);
                all &= ok;
            }
            other => { all = false; println!("{} {} port={}",s.name,match other {St::Stopped=>"stopped",St::Unmanaged=>"unmanaged",_=>"unknown"},s.port); }
        }
    }
    println!("{}",if all {"running"} else {"degraded"});
    if all { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
fn existing_path(p: Option<&PathBuf>, name: &str, dir: bool) -> R<PathBuf> {
    let p = p.ok_or_else(|| format!("{name} required"))?;
    if !p.is_absolute() || if dir { !p.is_dir() } else { !p.is_file() } { return Err(format!("{name} invalid or unavailable")); }
    fs::canonicalize(p).map_err(|_| format!("{name} unavailable"))
}
struct StartConfig { config_path: PathBuf, nats: PathBuf, node: PathBuf, web: PathBuf, store: PathBuf, backend: PathBuf, state: PathBuf, token: String, nats_conf: PathBuf, runtime: bool, nudge: bool }
fn preflight(c: &Config, config_path: Option<&Path>) -> R<StartConfig> {
    let sv = &c.services;
    let config_path = config_path.ok_or("explicit or default bridge.toml required for start")?.to_path_buf();
    let nats = existing_path(sv.nats_bin.as_ref(),"nats_bin",false)?;
    let node = existing_path(sv.node_bin.as_ref(),"node_bin",false)?;
    let web = existing_path(sv.web_dir.as_ref(),"web_dir",true)?;
    let store = existing_path(sv.nats_store_dir.as_ref(),"nats_store_dir",true)?;
    let backend = existing_path(Some(&env::current_exe().map_err(|e|e.to_string())?.with_file_name("bridge-backend")),"backend binary",false)?;
    for p in [&nats,&node,&backend] { if fs::metadata(p).map_err(|e|e.to_string())?.permissions().mode() & 0o111 == 0 { return Err("service binary is not executable".into()); } }
    if !web.join("node_modules/next/dist/bin/next").is_file() || !web.join(".next/BUILD_ID").is_file() { return Err("Web production build unavailable".into()); }
    let runtime = sv.runtime_enabled.ok_or("runtime_enabled must be explicit")?;
    let nudge = sv.nudge_enabled.ok_or("nudge_enabled must be explicit")?;
    if nudge && !runtime { return Err("nudge requires runtime".into()); }
    let state = sv.state_file.clone().ok_or("state_file required")?;
    if !state.is_absolute() || !state.parent().is_some_and(|p|p.is_dir()) { return Err("state_file path invalid".into()); }
    if runtime {
        let ax = existing_path(sv.ax_bin_dir.as_ref(),"ax_bin_dir",true)?;
        for f in ["bridge-ax","bridge-gpt-send"] { if !ax.join(f).is_file() { return Err("GPT worker missing".into()); } }
        existing_path(sv.pm_pause_file.as_ref(),"pm_pause_file",false)?;
        if !sv.gpt_bundle_id.as_deref().is_some_and(|x|x.split('.').count()>1) ||
           !sv.muse_session_id.as_deref().is_some_and(|x|!x.trim().is_empty()) ||
           !sv.muse_cli_cmd.as_deref().and_then(|x|x.split_whitespace().next()).is_some_and(|x|Path::new(x).is_absolute() && Path::new(x).is_file()) { return Err("explicit Agent identity/absolute CLI required".into()); }
    }
    let token = read_token(c)?;
    // A07: dedicated token -> protected nats-server config (0600).
    // Token never in argv/URL/log; only in this trusted local file.
    let nats_token = c.nats_token().map_err(|e| e.to_string())?;
    if nats_token == token { return Err("nats token must differ from api token".into()); }
    let nats_conf = c.data_dir.join("nats-auth.conf");
    {
        use std::io::Write as _;
        let body = format!("authorization {{ token: \"{}\" }}\n", nats_token);
        // F02: exclusive-create private temp (never follow/truncate an
        // existing path), verify before writing, atomic rename, cleanup.
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let tmp = c.data_dir.join(format!(".nats-auth.conf.{}.{}.tmp", std::process::id(), nonce));
        let created = std::cell::Cell::new(false);
        let write_result = (|| -> R<()> {
            let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600)
                .open(&tmp).map_err(|_| "nats auth config write failed".to_string())?;
            created.set(true);
            let m = f.metadata().map_err(|_| "nats auth config write failed".to_string())?;
            if !m.is_file() || m.permissions().mode() & 0o077 != 0 {
                return Err("nats auth config write failed".into());
            }
            f.write_all(body.as_bytes()).map_err(|_| "nats auth config write failed".to_string())?;
            f.sync_all().map_err(|_| "nats auth config write failed".to_string())?;
            drop(f);
            fs::rename(&tmp, &nats_conf).map_err(|_| "nats auth config write failed".to_string())?;
            Ok(())
        })();
        if write_result.is_err() && created.get() { let _ = fs::remove_file(&tmp); }
        write_result?;
    }
    let _ = svcs(c)?;
    Ok(StartConfig{config_path,nats,node,web,store,backend,state,token,nats_conf,runtime,nudge})
}
fn base_cmd(exe: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env_clear().current_dir(cwd).process_group(0);
    for key in ["HOME","PATH","USER","LOGNAME","TMPDIR","LANG","LC_ALL","LC_CTYPE","__CF_USER_TEXT_ENCODING"] {
        if let Some(value)=env::var_os(key) { cmd.env(key,value); }
    }
    cmd
}
fn launch_cmd(c:&Config,s:&Svc,p:&StartConfig)->Command{
    let sv=&c.services;
    match s.name {
        "nats"=>{let mut cmd=base_cmd(&p.nats,&c.data_dir);
            cmd.args(["-js","-a","127.0.0.1","-p",&s.port.to_string(),"-sd"]).arg(&p.store)
                .arg("-c").arg(&p.nats_conf);cmd}
        "backend"=>{let mut cmd=base_cmd(&p.backend,&c.data_dir);
            cmd.env("BRIDGE_CONFIG",&p.config_path).env("BRIDGE_RUNTIME",if p.runtime{"1"}else{"0"})
                .env("BRIDGE_PM_NUDGE",if p.nudge{"1"}else{"0"}).env("BRIDGE_STATE_FILE",&p.state)
                .env("BRIDGE_API_TOKEN",&p.token);
            if !p.runtime { cmd.env("BRIDGE_LOCK_FILE",sender_lock_path(c)); }
            if let Some(v)=&sv.ax_bin_dir{cmd.env("BRIDGE_AX_BIN_DIR",v);}
            if let Some(v)=&sv.gpt_bundle_id{cmd.env("BRIDGE_GPT_BUNDLE_ID",v);}
            if let Some(v)=&sv.muse_cli_cmd{cmd.env("BRIDGE_MUSE_CLI_CMD",v);}
            if let Some(v)=&sv.muse_session_id{cmd.env("BRIDGE_MUSE_CLI_SESSION_ID",v);}
            if let Some(v)=&sv.pm_pause_file{cmd.env("PM_PAUSE_FILE",v);}
            cmd}
        _=>{let mut cmd=base_cmd(&p.node,&p.web);
            cmd.arg(p.web.join("node_modules/next/dist/bin/next")).args(["start","-H","127.0.0.1","-p",&s.port.to_string()])
                .env("BRIDGE_API_TOKEN",&p.token).env("BRIDGE_API_PORT",c.api_port.to_string());cmd}
    }
}
fn spawn_logged(cmd: &mut Command, log: &Path) -> R<Child> {
    let f=OpenOptions::new().create(true).append(true).mode(0o600).open(log).map_err(|e|e.to_string())?;
    let err=f.try_clone().map_err(|e|e.to_string())?;
    cmd.stdin(Stdio::null()).stdout(f).stderr(err).spawn().map_err(|e|e.to_string())
}
fn signal(id:&Identity)->R<()>{
    if !owned(id)? { return Err("process identity changed; refusing signal".into()); }
    let ok=Command::new("kill").args(["-TERM",&id.pid.to_string()]).status().map_err(|e|e.to_string())?.success();
    if !ok && owned(id)? { return Err("SIGTERM failed".into()); }
    Ok(())
}
fn stop_record(c:&Config,s:&Svc,r:&Record,mut child:Option<&mut Child>)->R<()>{
    // If readiness failed before the listener was recorded, capture it only
    // when verified as the root or its Web child. Never adopt an unrelated listener.
    let mut effective=r.clone();
    if effective.listener.is_none() && owned(&effective.root)? {
        if let Ok(Some(id))=listener_identity(s,&effective.root) { effective.listener=Some(id); }
    }
    let r=&effective;
    if owned(&r.root)? { signal(&r.root)?; }
    if let Some(l)=&r.listener { if l.pid!=r.root.pid && owned(l)? { signal(l)?; } }
    let deadline=Instant::now()+Duration::from_secs(65);
    let mut killed=false;
    let mut kill_deadline=None;
    loop {
        if let Some(p)=child.as_deref_mut(){let _=p.try_wait();}
        let root=identity(r.root.pid)?;
        if root.as_ref().is_some_and(|id|id!=&r.root) { return Err("root pid reused during stop".into()); }
        let listener=match &r.listener {
            Some(l) if l.pid!=r.root.pid=>{
                let current=identity(l.pid)?;
                if current.as_ref().is_some_and(|id|id!=l){return Err("listener pid reused during stop".into());}
                current.is_some()
            }
            _=>false,
        };
        if root.is_none()&&!listener {
            if listener_pid(s.port)?.is_some() || sender_locked(c,s)? { return Err("service listener or lock still occupied".into()); }
            match fs::remove_file(c.data_dir.join(s.file)) {Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e.to_string())}
            return Ok(());
        }
        if Instant::now()>=deadline && !killed {
            killed=true;
            let mut any=false;
            if owned(&r.root)? { any|=Command::new("kill").args(["-KILL",&r.root.pid.to_string()]).status().map(|s|s.success()).unwrap_or(false); }
            if let Some(l)=&r.listener { if l.pid!=r.root.pid && owned(l)? { any|=Command::new("kill").args(["-KILL",&l.pid.to_string()]).status().map(|s|s.success()).unwrap_or(false); } }
            if !any { return Err("stop timeout; record retained".into()); }
            kill_deadline=Some(Instant::now()+Duration::from_secs(5));
        }
        if kill_deadline.is_some_and(|d|Instant::now()>=d) { return Err("stop timeout after SIGKILL; record retained".into()); }
        thread::sleep(Duration::from_millis(100));
    }
}
// A child immediately after spawn is owned by this invocation even if recording fails.
// Prefer verified identity; do not drop the Child handle before compensating.
fn stop_unrecorded_child(child:&mut Child)->R<()> {
    if child.try_wait().map_err(|e|e.to_string())?.is_none(){
        let pid=child.id();
        if !Command::new("kill").args(["-TERM",&pid.to_string()]).status().map_err(|e|e.to_string())?.success(){return Err("new child SIGTERM failed".into());}
        let deadline=Instant::now()+Duration::from_secs(65);
        while child.try_wait().map_err(|e|e.to_string())?.is_none(){
            if Instant::now()>=deadline {return Err("new child failed to exit".into());}
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}
fn await_ready(c:&Config,s:&Svc,r:&mut Record,p:&StartConfig,child:&mut Child)->R<()> {
    let deadline=Instant::now()+Duration::from_secs(25);
    loop {
        if child.try_wait().map_err(|e|e.to_string())?.is_some(){return Err("service exited during startup".into());}
        if let Ok(Some(l))=listener_identity(s,&r.root){
            if r.listener.as_ref()!=Some(&l){r.listener=Some(l);atomic_record(c,s,r)?;}
            if ready(c,s,r,&p.token){return Ok(());}
        }
        if Instant::now()>=deadline{return Err("service readiness failed or listener identity unresolved".into());}
        thread::sleep(Duration::from_millis(200));
    }
}
fn start_one(c:&Config,s:&Svc,p:&StartConfig)->R<()>{
    if state(c,s)!=St::Stopped{return Err(format!("{} not stopped",s.name));}
    let stamp=config_stamp()?;
    let mut child=spawn_logged(&mut launch_cmd(c,s,p),&c.data_dir.join(format!("{}.log",s.name)))?;
    let expected=expected_exe(c,s);
    let deadline=Instant::now()+Duration::from_secs(2);
    let root=loop{match identity(child.id()){Ok(Some(id)) if Some(&id.exe)==expected.as_ref()=>break Ok(id),_ if Instant::now()>=deadline||!matches!(child.try_wait(),Ok(None))=>break Err("spawned process identity mismatch".to_string()),_=>thread::sleep(Duration::from_millis(50))}};
    let root=match root{Ok(r)=>r,Err(e)=>{stop_unrecorded_child(&mut child)?;return Err(e);}};
    let mut rec=Record{role:s.name.into(),port:s.port,config_stamp:stamp,root,listener:None};
    // Any failure after spawn must reclaim this child here:
    // start_inner only tracks services start_one reports as
    // started, so returning early would leak a live process.
    // Prefer identity-verified stop_record when our record is
    // on disk; otherwise stop the unrecorded child directly.
    let result=atomic_record(c,s,&rec).and_then(|()|await_ready(c,s,&mut rec,p,&mut child));
    if let Err(e)=result{
        let cleanup=match state(c,s){
            St::Running(ref r) if r.root.pid==rec.root.pid=>stop_record(c,s,r,Some(&mut child)),
            _=>stop_unrecorded_child(&mut child),
        };
        return Err(match cleanup{Ok(())=>e,Err(ce)=>format!("{e}; child cleanup failed: {ce}")});
    }
    println!("{} ready pid={}",s.name,rec.root.pid);
    Ok(())
}
fn start_inner(c:&Config,path:Option<&Path>)->R<()> {
    let p=preflight(c,path)?;
    let list=svcs(c)?;
    let mut initial=Vec::new();
    for s in &list {
        match state(c,s) {
            St::Running(r) if ready(c,s,&r,&p.token)=>initial.push(false),
            St::Stopped=>initial.push(true),
            _=>return Err(format!("{} unmanaged/unknown/degraded; refusing start",s.name)),
        }
    }
    let mut started:Vec<Svc>=Vec::new();
    let result=(||->R<()>{
        for (s,needed) in list.iter().zip(initial){
            if !needed{continue;}
            start_one(c,s,&p)?;
            started.push(s.clone());
        }
        for s in &list {
            if !matches!(state(c,s), St::Running(ref r) if ready(c,s,r,&p.token)) {
                return Err(format!("{} failed final readiness",s.name));
            }
        }
        Ok(())
    })();
    if let Err(e)=result{
        for s in started.iter().rev(){
            if let St::Running(r)=state(c,s){
                if let Err(reason)=stop_record(c,s,&r,None){eprintln!("{} rollback incomplete: {reason}",s.name);}
            }
        }
        return Err(e);
    }
    Ok(())
}
fn stop_inner(c:&Config)->R<()> {
    let list=svcs(c)?;
    let mut running=Vec::new();
    for s in &list{
        match state(c,s){St::Running(r)=>running.push((s,r)),St::Stopped=>{},_=>return Err(format!("{} unmanaged/unknown; refusing stop",s.name))}
    }
    for (s,r) in running.into_iter().rev(){
        if !matches!(state(c,s),St::Running(ref now) if now==&r){return Err(format!("{} identity changed",s.name));}
        stop_record(c,s,&r,None)?;
        println!("{} stopped",s.name);
    }
    Ok(())
}
fn command_lock(c:&Config)->R<File>{
    fs::create_dir_all(&c.data_dir).map_err(|e|e.to_string())?;
    let f=OpenOptions::new().create(true).read(true).write(true).mode(0o600).open(c.data_dir.join("cli.lock")).map_err(|e|e.to_string())?;
    // Interrupted is not contention. WouldBlock is retried for
    // a bounded 2s: a forked child can briefly inherit the lock
    // fd before exec closes it, which must not look like a real
    // competing CLI command. A holder beyond the bound is real
    // contention and is still refused.
    let deadline=Instant::now()+Duration::from_secs(2);
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(f),
            Err(fs::TryLockError::Error(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(fs::TryLockError::WouldBlock) if Instant::now()<deadline => thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("another CLI command running: {e:?}")),
        }
    }
}
fn copy_dir(src:&Path,dst:&Path)->R<()>{
    fs::create_dir_all(dst).map_err(|e|e.to_string())?;
    for e in fs::read_dir(src).map_err(|e|e.to_string())?{
        let e=e.map_err(|e|e.to_string())?; let to=dst.join(e.file_name());
        if e.path().is_dir(){copy_dir(&e.path(),&to)?;}else{fs::copy(e.path(),&to).map_err(|e|e.to_string())?;}
    } Ok(())
}
fn write_stage(stage:&Path,phase:&str,backup:&Path)->R<()>{
    let tmp=stage.with_extension("tmp");
    fs::write(&tmp,format!("{phase} {}",backup.display())).map_err(|e|e.to_string())?;
    fs::rename(&tmp,stage).map_err(|e|e.to_string())
}
fn recover_init_stage(c:&Config,path:Option<&Path>)->R<()>{
    let stage=c.data_dir.join(".init-stage");
    if !stage.exists(){return Ok(());}
    let text=fs::read_to_string(&stage).map_err(|e|e.to_string())?;
    let mut parts=text.splitn(2,' ');
    let phase=parts.next().unwrap_or(""); let backup=PathBuf::from(parts.next().unwrap_or(""));
    match phase{
        "BackingUp"|"BackedUp"=>{let _=fs::remove_file(&stage);Ok(())}
        "Cleaning"=>{stop_inner(c)?;let p=preflight(c,path)?;restore_init(c,&p,&backup)?;fs::remove_file(&stage).map_err(|e|e.to_string())}
        "Cleaned"=>{let _=fs::remove_file(&stage);Ok(())}
        // Starting interruption: reuse start_inner to fill in
        // stopped services (refuses unmanaged/unknown/degraded,
        // stage retained), never restore over live data, clear
        // marker only after final readiness passes.
        "Starting"=>{start_inner(c,path)?;fs::remove_file(&stage).map_err(|e|e.to_string())?;Ok(())}
        _=>Err("unknown init stage".into()),
    }
}
const MANIFEST:&str="backup-manifest.txt";
fn collect_files(base:&Path,dir:&Path,out:&mut Vec<(String,u64)>)->R<()>{
    for e in fs::read_dir(dir).map_err(|e|e.to_string())?{
        let e=e.map_err(|e|e.to_string())?;
        let path=e.path();
        if path.is_dir(){collect_files(base,&path,out)?;}
        else{
            let rel=path.strip_prefix(base).map_err(|e|e.to_string())?.to_string_lossy().replace('\\',"/");
            if rel!=MANIFEST{out.push((rel,e.metadata().map_err(|e|e.to_string())?.len()));}
        }
    }
    Ok(())
}
fn backup_files(backup:&Path)->R<Vec<(String,u64)>>{
    let mut out=Vec::new(); collect_files(backup,backup,&mut out)?; out.sort(); Ok(out)
}
fn backup_init(c:&Config,p:&StartConfig,backup:&Path)->R<()>{
    fs::create_dir_all(backup).map_err(|e|e.to_string())?;
    for name in ["bridge.sqlite3","bridge.sqlite3-wal","bridge.sqlite3-shm","backend.log","web.log","nats.log","patrol-gpt-capture.json","patrol-muse-capture.json"]{
        let src=c.data_dir.join(name);
        if src.exists(){fs::copy(&src,backup.join(name)).map_err(|e|e.to_string())?;}
    }
    if p.state.exists(){fs::copy(&p.state,backup.join("state.json")).map_err(|e|e.to_string())?;}
    let parent=p.state.parent().ok_or("state parent missing")?;
    let prefix=format!("{}.proof-",p.state.file_name().unwrap_or_default().to_string_lossy());
    for e in fs::read_dir(parent).map_err(|e|e.to_string())?{
        let e=e.map_err(|e|e.to_string())?;
        let n=e.file_name().to_string_lossy().to_string();
        if n.starts_with(&prefix){fs::copy(e.path(),backup.join(&n)).map_err(|e|e.to_string())?;}
    }
    if p.store.exists(){
        copy_dir(&p.store,&backup.join("nats-store"))?;
    }
    // Manifest of every backed-up original file (relative path
    // and size): database, JetStream, state, proof, patrol.
    // Restore refuses if any listed file is missing or resized,
    // so a lost credential can never silently delete the live one.
    let mut text=String::new();
    for (rel,size) in backup_files(backup)?{text.push_str(&format!("{rel}\t{size}\n"));}
    fs::write(backup.join(MANIFEST),text).map_err(|e|e.to_string())?;
    Ok(())
}
fn dir_size(p:&Path)->R<(u64,u64)>{
    let mut files=0u64; let mut bytes=0u64;
    for e in fs::read_dir(p).map_err(|e|e.to_string())?{
        let e=e.map_err(|e|e.to_string())?;
        if e.path().is_dir(){let (f,b)=dir_size(&e.path())?;files+=f;bytes+=b;}
        else{files+=1;bytes+=e.metadata().map_err(|e|e.to_string())?.len();}
    }
    Ok((files,bytes))
}
fn verify_backup(c:&Config,p:&StartConfig,backup:&Path)->R<()>{
    for name in ["bridge.sqlite3","bridge.sqlite3-wal","bridge.sqlite3-shm","backend.log","web.log","nats.log","patrol-gpt-capture.json","patrol-muse-capture.json"]{
        let src=c.data_dir.join(name); let dst=backup.join(name);
        if src.exists(){
            let a=fs::metadata(&src).map_err(|e|e.to_string())?.len();
            let b=fs::metadata(&dst).map_err(|_|format!("backup missing {name}"))?.len();
            if a!=b{return Err(format!("backup size mismatch {name}"));}
        }
    }
    if p.state.exists(){
        let a=fs::metadata(&p.state).map_err(|e|e.to_string())?.len();
        let b=fs::metadata(backup.join("state.json")).map_err(|_|"backup missing state.json".to_string())?.len();
        if a!=b{return Err("backup size mismatch state.json".into());}
    }
    if p.store.exists(){
        if dir_size(&p.store)?!=dir_size(&backup.join("nats-store"))?{return Err("backup size mismatch nats-store".into());}
    }
    Ok(())
}
fn validate_restore_backup(c:&Config,p:&StartConfig,backup:&Path)->R<()>{
    if !backup.is_dir(){return Err(format!("backup missing: {}",backup.display()));}
    let js=backup.join("nats-store");
    if !js.is_dir(){return Err("backup missing nats-store".into());}
    dir_size(&js)?;
    let db=backup.join("bridge.sqlite3");
    if c.data_dir.join("bridge.sqlite3").exists() && !db.exists(){
        return Err("backup missing bridge.sqlite3".into());
    }
    if db.exists(){
        let head=fs::read(&db).map_err(|e|e.to_string())?;
        if head.len()<16 || &head[..16]!=b"SQLite format 3\0"{
            return Err("backup bridge.sqlite3 corrupt (bad header)".into());
        }
    }
    // Manifest must list exactly the files present, each with
    // its original size. Missing manifest (old backup), missing
    // or resized listed file, or unlisted extra file: refuse.
    let manifest=fs::read_to_string(backup.join(MANIFEST)).map_err(|_|"backup manifest missing".to_string())?;
    let mut listed:Vec<(String,u64)>=Vec::new();
    for line in manifest.lines(){
        let (rel,size)=line.rsplit_once('\t').ok_or("backup manifest corrupt")?;
        if rel.is_empty()||rel.starts_with('/')||rel.split('/').any(|x|x==".."){return Err("backup manifest corrupt path".into());}
        listed.push((rel.to_string(),size.parse::<u64>().map_err(|_|"backup manifest corrupt size".to_string())?));
    }
    listed.sort();
    if listed!=backup_files(backup)?{return Err("backup manifest mismatch: file missing, resized or extra".into());}
    let prefix=format!("{}.proof-",p.state.file_name().unwrap_or_default().to_string_lossy());
    for e in fs::read_dir(backup).map_err(|e|e.to_string())?{
        let e=e.map_err(|e|e.to_string())?;
        let n=e.file_name().to_string_lossy().to_string();
        if n.starts_with(&prefix){
            let md=e.metadata().map_err(|e|e.to_string())?;
            if !md.is_file() || md.len()==0{return Err(format!("backup proof corrupt: {n}"));}
            fs::read(e.path()).map_err(|e|e.to_string())?;
        }
    }
    let st=backup.join("state.json");
    if st.exists(){fs::read(&st).map_err(|e|e.to_string())?;}
    Ok(())
}
fn restore_init(c:&Config,p:&StartConfig,backup:&Path)->R<()>{
    validate_restore_backup(c,p,backup)?;
    for name in ["bridge.sqlite3","bridge.sqlite3-wal","bridge.sqlite3-shm","backend.log","web.log","nats.log","patrol-gpt-capture.json","patrol-muse-capture.json"]{
        let src=backup.join(name); let dst=c.data_dir.join(name);
        if src.exists(){fs::copy(&src,&dst).map_err(|e|e.to_string())?;}
        else if dst.exists(){fs::remove_file(&dst).map_err(|e|e.to_string())?;}
    }
    let js=backup.join("nats-store");
    if !js.exists(){return Err("backup missing nats-store".into());}
    if p.store.exists(){fs::remove_dir_all(&p.store).map_err(|e|e.to_string())?;}
    copy_dir(&js,&p.store)?;
    if let Some(parent)=p.state.parent(){
        let prefix=format!("{}.proof-",p.state.file_name().unwrap_or_default().to_string_lossy());
        for e in fs::read_dir(parent).map_err(|e|e.to_string())?{let e=e.map_err(|e|e.to_string())?;let n=e.file_name().to_string_lossy().to_string();if n.starts_with(&prefix){fs::remove_file(e.path()).map_err(|e|e.to_string())?;}}
        for e in fs::read_dir(backup).map_err(|e|e.to_string())?{let e=e.map_err(|e|e.to_string())?;let n=e.file_name().to_string_lossy().to_string();if n.starts_with(&prefix){fs::copy(e.path(),parent.join(&n)).map_err(|e|e.to_string())?;}}
    }
    let st=backup.join("state.json");
    if st.exists(){fs::copy(&st,&p.state).map_err(|e|e.to_string())?;}
    else if p.state.exists(){fs::remove_file(&p.state).map_err(|e|e.to_string())?;}
    Ok(())
}
fn init_inner(c:&Config,path:Option<&Path>)->R<()>{
    let p=preflight(c,path)?;
    // State missing but proof present: refuse before stopping
    // anything, so a later backend start cannot orphan-clean
    // the proof files that prove unclosed work exists.
    if !p.state.exists(){
        if let Some(parent)=p.state.parent(){
            let prefix=format!("{}.proof-",p.state.file_name().unwrap_or_default().to_string_lossy());
            for e in fs::read_dir(parent).map_err(|e|e.to_string())?{
                let e=e.map_err(|e|e.to_string())?;
                if e.file_name().to_string_lossy().starts_with(&prefix){
                    return Err("state file missing but proof files exist; refusing init".into());
                }
            }
        }
    }
    let stamp0=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_secs()).unwrap_or(0);
    if c.data_dir.join(format!("backup-init-{stamp0}")).exists(){return Err("backup dir exists".into());}
    stop_inner(c)?;
    let backup=c.data_dir.join(format!("backup-init-{stamp0}"));
    let stage=c.data_dir.join(".init-stage");
    if backup.exists(){return Err("backup dir exists".into());}
    write_stage(&stage,"BackingUp",&backup)?;
    if let Err(e)=backup_init(c,&p,&backup).and_then(|()|verify_backup(c,&p,&backup)){let _=start_inner(c,path);return Err(format!("backup failed, original retained: {e}"));}
    write_stage(&stage,"Cleaning",&backup)?;
    let result=(||->R<()>{
        let rt=tokio::runtime::Runtime::new().map_err(|e|e.to_string())?;
        rt.block_on(async{
            let f=Factory::open(&c.data_dir).await.map_err(|e|e.to_string())?;
            let r=f.reset_history().await.map_err(|e|e.to_string());
            f.close().await; r
        })?;
        let protected=bridge_backend::runtime::protected_seqs(&p.state)?;
        let list=svcs(c)?; let nats=list.iter().find(|s|s.name=="nats").ok_or("nats svc missing")?.clone();
        start_one(c,&nats,&p)?;
        let purge=(||->R<()>{
            let rt=tokio::runtime::Runtime::new().map_err(|e|e.to_string())?;
            let token=c.nats_token().map_err(|e|e.to_string())?;
            let state_exists=p.state.exists();
            rt.block_on(async{let ch=Channel::connect(&c.nats_url,&token).await.map_err(|e|e.to_string())?;if !state_exists && ch.history_present().await.map_err(|e|e.to_string())?{return Err("state file missing but communication history exists; refusing cleanup".to_string());}ch.purge_acked_history(&protected).await.map_err(|e|e.to_string())})?;
            Ok(())
        })();
        let stop=match state(c,&nats){St::Running(r)=>stop_record(c,&nats,&r,None),St::Stopped=>Ok(()),_=>Err("nats state unknown".into())};
        stop?; purge?;
        for name in ["backend.log","web.log","nats.log"]{let f=c.data_dir.join(name);if f.exists(){fs::write(&f,"").map_err(|e|e.to_string())?;}}
        Ok(())
    })();
    if let Err(e)=result{
        let list=svcs(c)?; if !list.iter().all(|s|matches!(state(c,s),St::Stopped)){return Err(format!("init failed {e}; services not confirmed stopped, backup retained {}",backup.display()));}
        match restore_init(c,&p,&backup){Ok(())=>{if let Err(se)=write_stage(&stage,"Cleaned",&backup){return Err(format!("stage update failed: {se}"));}match start_inner(c,path){Ok(())=>{let _=fs::remove_file(&stage);return Err(format!("init failed, restored: {e}"));},Err(se)=>return Err(format!("init failed {e}; restore ok but start failed: {se}"))}},Err(re)=>return Err(format!("init failed {e}; restore failed: {re}"))}
    }
    write_stage(&stage,"Cleaned",&backup)?;
    write_stage(&stage,"Starting",&backup)?;
    start_inner(c,path)?;
    let _=fs::remove_file(&stage);
    println!("init complete; backup {}",backup.display());
    Ok(())
}
fn run()->R<ExitCode>{
    let a:Vec<String>=env::args().skip(1).collect();
    let cmd=match a.as_slice(){[cmd]=>cmd.as_str(),_=>return Err("usage: bridge <start|stop|restart|status|version|init>".into())};
    if cmd=="version"{println!("bridge {}",env!("CARGO_PKG_VERSION"));return Ok(ExitCode::SUCCESS);}
    let path=Config::effective_path().map_err(|e|e.to_string())?;
    let c=match &path{Some(p)=>Config::load(p),None=>Config::defaults()}.map_err(|e|e.to_string())?;
    if cmd=="status"{return Ok(status(&c));}
    if !matches!(cmd,"start"|"stop"|"restart"|"init"){return Err("invalid command".into());}
    let _lock=command_lock(&c)?;
    if matches!(cmd,"start"|"restart"|"init"){recover_init_stage(&c,path.as_deref())?;}
    match cmd{
        "start"=>start_inner(&c,path.as_deref())?,
        "stop"=>stop_inner(&c)?,
        "restart"=>{preflight(&c,path.as_deref())?;stop_inner(&c)?;start_inner(&c,path.as_deref())?;}
        "init"=>init_inner(&c,path.as_deref())?,
        _=>unreachable!(),
    }
    Ok(ExitCode::SUCCESS)
}
fn main()->ExitCode{match run(){Ok(code)=>code,Err(e)=>{eprintln!("{e}");ExitCode::FAILURE}}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn process_identity_is_not_argv_or_pid_only(){
        let me=identity(std::process::id()).unwrap().unwrap();
        assert!(owned(&me).unwrap());
        let mut stale=me.clone();stale.started=stale.started.saturating_sub(1);
        assert!(!owned(&stale).unwrap());
        let mut wrong=me;wrong.exe=PathBuf::from("/definitely-not-the-executable");
        assert!(!owned(&wrong).unwrap());
    }
    #[test]
    fn command_lock_serializes_and_recovers_on_drop(){
        let mut c=Config::defaults().unwrap();
        c.data_dir=std::env::temp_dir().join(format!("bridge-cli-lock-{}-{:?}",std::process::id(),std::thread::current().id()));
        let first=command_lock(&c).unwrap();
        assert!(command_lock(&c).is_err());
        drop(first);
        drop(command_lock(&c).unwrap());
        fs::remove_dir_all(&c.data_dir).unwrap();
    }
    #[test]
    fn stamp_ignores_only_nudge_toggle(){
        let a="data_dir='/tmp/x'\n[services]\nruntime_enabled=true\nnudge_enabled=true # keep\n";
        let b=a.replace("nudge_enabled=true","nudge_enabled=false");
        assert!(stamp_matches_text(stamp_of(a.as_bytes()),a));
        assert!(stamp_matches_text(stamp_of(a.as_bytes()),b.as_str()));
        assert!(stamp_matches_text(stamp_of(b.as_bytes()),a));
        // Deleted field, other/combined changes never pass.
        let deleted=a.replace("nudge_enabled=true # keep\n","");
        assert!(!stamp_matches_text(stamp_of(a.as_bytes()),deleted.as_str()));
        let other=b.replace("runtime_enabled=true","runtime_enabled=false");
        assert!(!stamp_matches_text(stamp_of(a.as_bytes()),other.as_str()));
        let comment=b.replace("# keep","# changed");
        assert!(!stamp_matches_text(stamp_of(a.as_bytes()),comment.as_str()));
        // Invalid / non-bool never passes fallback.
        assert!(!stamp_matches_text(stamp_of(a.as_bytes()),"[services\n"));
        assert!(!stamp_matches_text(stamp_of(a.as_bytes()),"[services]\nnudge_enabled='x'\n"));
        // Inline table / dotted key / spacing+CRLF exact-byte flip.
        let inline="services={nudge_enabled=true}\n";
        assert!(stamp_matches_text(stamp_of(inline.as_bytes()),"services={nudge_enabled=false}\n"));
        let dotted="services.nudge_enabled = true # c\r\n";
        assert!(stamp_matches_text(stamp_of(dotted.as_bytes()),"services.nudge_enabled = false # c\r\n"));
        assert!(!stamp_matches_text(stamp_of(dotted.as_bytes()),"services.nudge_enabled=false # c\r\n"));
    }
    #[test]
    fn stop_record_sigkills_sigterm_ignoring_process(){
        let dir=std::env::temp_dir().join(format!("bridge-stop-test-{}",std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut c=Config::defaults().unwrap(); c.data_dir=dir.clone();
        let s=Svc{name:"web",file:"web.pid",port:19999};
        let mut child=Command::new("sh").args(["-c","trap '' TERM; while :; do :; done"]).spawn().unwrap();
        thread::sleep(Duration::from_millis(300));
        let id=identity(child.id()).unwrap().unwrap();
        let r=Record{role:"web".into(),port:19999,config_stamp:0,root:id.clone(),listener:Some(id)};
        fs::write(dir.join("web.pid"),serde_json::to_string(&r).unwrap()).unwrap();
        let result=stop_record(&c,&s,&r,Some(&mut child));
        let _=child.kill(); let _=child.wait();
        assert!(result.is_ok(),"{result:?}");
        assert!(!dir.join("web.pid").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn init_backup_restore_roundtrip(){
        let dir=std::env::temp_dir().join(format!("bridge-init-test-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir); fs::create_dir_all(dir.join("store/sub")).unwrap();
        fs::write(dir.join("bridge.sqlite3"),b"SQLite format 3\0db").unwrap();
        fs::write(dir.join("store/sub/f"),"js").unwrap();
        fs::write(dir.join("state.json"),"st").unwrap(); fs::write(dir.join("state.json.proof-gpt-123.json"),"proof").unwrap();
        let mut c=Config::defaults().unwrap(); c.data_dir=dir.clone();
        let p=StartConfig{config_path:dir.join("bridge.toml"),nats:dir.clone(),node:dir.clone(),web:dir.clone(),store:dir.join("store"),backend:dir.clone(),state:dir.join("state.json"),token:String::new(),nats_conf:dir.clone(),runtime:false,nudge:false};
        let backup=dir.join("backup");
        backup_init(&c,&p,&backup).unwrap();
        assert_eq!(fs::read(backup.join("bridge.sqlite3")).unwrap(),b"SQLite format 3\0db");
        assert_eq!(fs::read_to_string(backup.join("nats-store/sub/f")).unwrap(),"js");
        assert!(backup.join("state.json.proof-gpt-123.json").exists()); fs::remove_file(dir.join("state.json.proof-gpt-123.json")).unwrap(); fs::write(dir.join("bridge.sqlite3"),"corrupt").unwrap();
        restore_init(&c,&p,&backup).unwrap();
        assert_eq!(fs::read(dir.join("bridge.sqlite3")).unwrap(),b"SQLite format 3\0db");
        assert!(!dir.join("store/nats-store").exists()); assert_eq!(fs::read_to_string(dir.join("state.json.proof-gpt-123.json")).unwrap(),"proof");
        let stage=dir.join(".init-stage"); write_stage(&stage,"Cleaning",&backup).unwrap();
        assert!(fs::read_to_string(&stage).unwrap().starts_with("Cleaning "));
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn snapshot_requires_actual_pid(){
        assert_eq!(snapshot_pid(br#"{"pid":42}"#),Some(42));
        assert_eq!(snapshot_pid(br#"{"pid":"42"}"#),None);
        assert_eq!(snapshot_pid(br#"{"pid":4294967296}"#),None);
    }
}
