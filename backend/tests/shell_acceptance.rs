//! Issue44 Shell Executor acceptance: real loopback REST entry,
//! dedup with a side-effect counter, contract rejection, timeout,
//! snapshot, restart recovery, and (isolated NATS) Channel receipt.
use bridge_backend::api::{router, ApiState};
use bridge_backend::channel::Channel;
use bridge_backend::executor::ShellService;
use bridge_backend::factory::*;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "bridge-issue44-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn serve(factory: Factory, channel: Option<Arc<Channel>>) -> u16 {
    serve_shell(factory, channel, Default::default()).await
}

async fn serve_shell(
    factory: Factory,
    channel: Option<Arc<Channel>>,
    shell: ShellService,
) -> u16 {
    let slot = Arc::new(std::sync::RwLock::new(channel));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router(ApiState {
                factory: Some(factory),
                token: Some("test-token".into()),
                telemetry: None,
                heartbeat: None,
                heartbeat_secs: 5,
                system: None,
                channel: slot,
                shell: Arc::new(shell),
                runtime: None,
            }),
        )
        .await;
    });
    port
}

async fn http(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (u16, serde_json::Value) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let body = body.unwrap_or("");
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status: u16 = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    let json_start = out.find("\r\n\r\n").map(|i| i + 4).unwrap_or(out.len());
    let value = serde_json::from_str(&out[json_start..]).unwrap_or(serde_json::Value::Null);
    (status, value)
}

async fn wait_terminal(port: u16, request_id: &str) -> serde_json::Value {
    for _ in 0..100 {
        let (status, v) = http(
            port,
            "GET",
            &format!("/api/v1/shell/executions/{request_id}"),
            Some("test-token"),
            None,
        )
        .await;
        if status == 404 {
            // Claim task may not have landed yet (disconnect case).
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        }
        assert_eq!(status, 200, "{v}");
        if v["status"] != "running" {
            // notify settles right after the terminal write
            for _ in 0..240 {
                let (_, v2) = http(
                    port,
                    "GET",
                    &format!("/api/v1/shell/executions/{request_id}"),
                    Some("test-token"),
                    None,
                )
                .await;
                if v2["notifyStatus"] != "pending" {
                    return v2;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            return v;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("execution {request_id} never reached terminal state");
}

fn body(request_id: &str, argv: &[&str], timeout: u64) -> String {
    serde_json::json!({
        "requestId": request_id,
        "projectId": "p1",
        "argv": argv,
        "timeoutSecs": timeout,
        "target": "muse",
    })
    .to_string()
}

#[tokio::test]
async fn shell_api_entry_dedup_contract_and_snapshot() {
    let data = tmp("data");
    let root = tmp("root");
    let f = Factory::open(&data).await.unwrap();
    f.add_project(ProjectCreate {
        id: "p1".into(),
        name: "p1".into(),
        root: root.to_string_lossy().into_owned(),
        repository: None,
    })
    .await
    .unwrap();
    let port = serve(f.clone(), None).await;

    // E02 contract: every rejection is zero execution.
    assert_eq!(
        http(port, "POST", "/api/v1/shell/executions", None, Some(&body("x1", &["pwd"], 5)))
            .await
            .0,
        401
    );
    for (id, payload, want) in [
        (
            "bad-cwd",
            r#"{"requestId":"bad-cwd","projectId":"p1","argv":["pwd"],"timeoutSecs":5,"target":"muse","cwd":"/etc"}"#,
            400,
        ),
        (
            "bad-env",
            r#"{"requestId":"bad-env","projectId":"p1","argv":["pwd"],"timeoutSecs":5,"target":"muse","env":{"A":"B"}}"#,
            400,
        ),
        ("bad-cmd", &body("bad-cmd", &["rm", "-rf", "."], 5), 400),
        ("bad-sh", &body("bad-sh", &["sh", "-c", "pwd"], 5), 400),
        ("bad-path", &body("bad-path", &["/bin/pwd"], 5), 400),
        ("bad-timeout", &body("bad-timeout", &["pwd"], 0), 400),
        (
            "bad-project",
            r#"{"requestId":"bad-project","projectId":"nope","argv":["pwd"],"timeoutSecs":5,"target":"muse"}"#,
            404,
        ),
        (
            "bad-target",
            r#"{"requestId":"bad-target","projectId":"p1","argv":["pwd"],"timeoutSecs":5,"target":"root"}"#,
            400,
        ),
    ] {
        let (status, v) = http(
            port,
            "POST",
            "/api/v1/shell/executions",
            Some("test-token"),
            Some(payload),
        )
        .await;
        assert_eq!(status, want, "{id}: {v}");
        assert!(
            f.shell_execution(id).await.unwrap().is_none(),
            "{id} must not be recorded/executed"
        );
    }

    // Real entry: pwd runs in the registered root.
    let (status, v) = http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-pwd", &["pwd"], 5)),
    )
    .await;
    assert_eq!(status, 202, "{v}");
    let done = wait_terminal(port, "r-pwd").await;
    println!("r-pwd {done}");
    assert_eq!(done["status"], "succeeded");
    assert_eq!(done["exitCode"], 0);
    assert!(
        done["stdout"]
            .as_str()
            .unwrap()
            .contains(&root.canonicalize().unwrap().to_string_lossy().into_owned()),
        "{done}"
    );
    assert_eq!(done["notifyStatus"], "unavailable");

    // E04 dedup: side-effect counter, concurrent duplicate POSTs.
    let counter_body = body(
        "r-count",
        &[
            "node",
            "-e",
            "require('fs').appendFileSync('counter.txt','x\\n')",
        ],
        10,
    );
    let (a, b) = tokio::join!(
        http(port, "POST", "/api/v1/shell/executions", Some("test-token"), Some(&counter_body)),
        http(port, "POST", "/api/v1/shell/executions", Some("test-token"), Some(&counter_body)),
    );
    assert_eq!(a.0, 202, "{a:?}");
    assert_eq!(b.0, 202, "{b:?}");
    let done = wait_terminal(port, "r-count").await;
    assert_eq!(done["status"], "succeeded", "{done}");
    let lines = std::fs::read_to_string(root.join("counter.txt")).unwrap();
    assert_eq!(lines.lines().count(), 1, "exactly one execution");
    // Retry after terminal: same record, still one execution.
    let (status, _) = http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&counter_body),
    )
    .await;
    assert_eq!(status, 202);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        std::fs::read_to_string(root.join("counter.txt"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    // Same ID, different payload: conflict, zero execution.
    let (status, _) = http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-count", &["pwd"], 5)),
    )
    .await;
    assert_eq!(status, 409);

    // Real nonzero exit and timeout.
    http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-exit7", &["node", "-e", "process.exit(7)"], 5)),
    )
    .await;
    let done = wait_terminal(port, "r-exit7").await;
    assert_eq!(done["status"], "failed");
    assert_eq!(done["exitCode"], 7);
    http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-timeout", &["sleep", "5"], 1)),
    )
    .await;
    let done = wait_terminal(port, "r-timeout").await;
    assert_eq!(done["status"], "timed_out", "{done}");
    assert!(done["exitCode"].is_null());

    // Snapshot shell is real data, latest + counts + tools.
    let (status, snap) = http(port, "GET", "/api/v1/factory/snapshot", Some("test-token"), None).await;
    assert_eq!(status, 200);
    println!("shell snapshot {}", snap["shell"]);
    assert_eq!(snap["shell"]["state"], "fresh");
    assert!(snap["shell"]["value"]["total"].as_i64().unwrap() >= 4);
    assert_eq!(snap["shell"]["value"]["running"], 0);
    assert!(snap["shell"]["value"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "git" && t["available"] == true));

    // OpenAPI carries the formal contract.
    let (status, doc) = http(port, "GET", "/api/v1/openapi.json", Some("test-token"), None).await;
    assert_eq!(status, 200);
    assert!(doc["paths"]["/api/v1/shell/executions"]["post"].is_object());
    assert!(doc["paths"]["/api/v1/shell/executions/{requestId}"]["get"].is_object());

    // Restart recovery: a running row becomes unknown, never re-run;
    // terminal rows stay queryable after reopen.
    match f
        .claim_shell_execution("r-orphan", "p1", &["pwd".into()], 5, "muse")
        .await
        .unwrap()
    {
        ShellClaim::Claimed(_) => {}
        _ => panic!("orphan claim"),
    }
    // Terminal row with pending notify: may or may not have been
    // published before restart -> unknown, never resent.
    match f
        .claim_shell_execution("r-pending-notify", "p1", &["pwd".into()], 5, "muse")
        .await
        .unwrap()
    {
        ShellClaim::Claimed(_) => {}
        _ => panic!("pending claim"),
    }
    f.finish_shell_execution(
        "r-pending-notify",
        &bridge_backend::executor::ExecResult {
            status: "succeeded".into(),
            exit_code: Some(0),
            signal: None,
            stdout: "ok".into(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
            duration_ms: 1,
        },
    )
    .await
    .unwrap();
    f.close().await;
    let f2 = Factory::open(&data).await.unwrap();
    assert_eq!(f2.recover_shell_executions().await.unwrap(), 1);
    let pending = f2
        .shell_execution("r-pending-notify")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pending.status, "succeeded");
    assert_eq!(pending.notify_status, "unknown");
    let orphan = f2.shell_execution("r-orphan").await.unwrap().unwrap();
    assert_eq!(orphan.status, "unknown");
    assert_eq!(orphan.notify_status, "unavailable");
    let pwd = f2.shell_execution("r-pwd").await.unwrap().unwrap();
    assert_eq!(pwd.status, "succeeded");
    println!("PASS shell_api_entry_dedup_contract_and_snapshot");
}

#[tokio::test]
#[ignore = "spawns its own isolated nats-server on 14224"]
async fn shell_channel_receipt_isolated() {
    // The test starts and owns its broker; it never kills an
    // externally supplied PID and never touches production 14222.
    let bin = std::env::var("ISSUE44_NATS_BIN")
        .unwrap_or_else(|_| "/opt/homebrew/bin/nats-server".into());
    let store = tmp("receipt-nats-store");
    let mut nats = std::process::Command::new(&bin)
        .args(["-js", "-p", "14224", "-sd"])
        .arg(&store)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn isolated nats-server");
    let url = "nats://127.0.0.1:14224";
    for _ in 0..50 {
        if std::net::TcpStream::connect("127.0.0.1:14224").is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let data = tmp("receipt-data");
    let root = tmp("receipt-root");
    let f = Factory::open(&data).await.unwrap();
    f.add_project(ProjectCreate {
        id: "p1".into(),
        name: "p1".into(),
        root: root.to_string_lossy().into_owned(),
        repository: None,
    })
    .await
    .unwrap();
    let ch = Arc::new(
        Channel::connect_stream(url, "AGENT_SHELL44", None)
            .await
            .unwrap(),
    );
    let consumer = ch.consumer("muse").await.unwrap();
    let port = serve(f.clone(), Some(ch.clone())).await;
    let (status, v) = http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-receipt", &["echo", "receipt-check"], 5)),
    )
    .await;
    assert_eq!(status, 202, "{v}");
    let done = wait_terminal(port, "r-receipt").await;
    println!("r-receipt {done}");
    assert_eq!(done["status"], "succeeded");
    assert_eq!(done["notifyStatus"], "queued");
    println!("consumer_info muse: {:?}", ch.consumer_info("muse").await);
    let (receipt, msg) = ch
        .fetch_next("muse", &consumer)
        .await
        .unwrap()
        .expect("receipt delivered via Channel");
    println!("receipt body: {receipt}");
    assert!(receipt.contains("[Bridge Shell Executor]"));
    assert!(receipt.contains("requestId=r-receipt"));
    assert!(receipt.contains("status=succeeded"));
    msg.double_ack().await.unwrap();
    // Publish ack loss: kill only the broker this test spawned
    // (verified ownership via its Child handle), then execute;
    // notify must become unknown, the command must not re-run,
    // and no receipt is resent.
    {
        nats.kill().unwrap();
        let _ = nats.wait();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let (status, _) = http(
            port,
            "POST",
            "/api/v1/shell/executions",
            Some("test-token"),
            Some(&body(
                "r-ack-loss",
                &[
                    "node",
                    "-e",
                    "require('fs').appendFileSync('ack.txt','x\\n')",
                ],
                10,
            )),
        )
        .await;
        assert_eq!(status, 202);
        let done = wait_terminal(port, "r-ack-loss").await;
        println!("r-ack-loss {done}");
        assert_eq!(done["status"], "succeeded");
        assert_eq!(done["notifyStatus"], "unknown");
        assert_eq!(
            std::fs::read_to_string(root.join("ack.txt"))
                .unwrap()
                .lines()
                .count(),
            1
        );
    }
    println!("PASS shell_channel_receipt_isolated");
}

#[tokio::test]
async fn shell_disconnect_progress_and_closed_gate() {
    let data = tmp("disc-data");
    let root = tmp("disc-root");
    let f = Factory::open(&data).await.unwrap();
    f.add_project(ProjectCreate {
        id: "p1".into(),
        name: "p1".into(),
        root: root.to_string_lossy().into_owned(),
        repository: None,
    })
    .await
    .unwrap();
    let shell = ShellService::default();
    let port = serve_shell(f.clone(), None, shell.clone()).await;
    // Disconnect DURING claim: hold the claim gate so the claim
    // task is blocked before claiming, send POST, disconnect,
    // then release. The independent task must still claim and
    // execute exactly once; no ownerless running row.
    {
        let guard = shell.claim_gate().await.expect("gate open");
        let payload = body(
            "r-claim-disconnect",
            &[
                "node",
                "-e",
                "require('fs').appendFileSync('claim.txt','x\\n')",
            ],
            10,
        );
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let req = format!(
            "POST /api/v1/shell/executions HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer test-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        drop(s);
        drop(guard);
        let done = wait_terminal(port, "r-claim-disconnect").await;
        assert_eq!(done["status"], "succeeded", "{done}");
        assert_eq!(
            std::fs::read_to_string(root.join("claim.txt"))
                .unwrap()
                .lines()
                .count(),
            1
        );
        println!("PASS claim-period disconnect");
    }
    // HTTP disconnect right after sending POST: claim/execute is
    // owned by the independent task, still completes exactly once.
    {
        let payload = body(
            "r-disconnect",
            &[
                "node",
                "-e",
                "setTimeout(()=>require('fs').appendFileSync('disc.txt','x\\n'),1500)",
            ],
            10,
        );
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let req = format!(
            "POST /api/v1/shell/executions HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer test-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        // Read the 202 (claim committed, execution running in the
        // independent task), then disconnect mid-execution.
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).await.unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains("202"));
        drop(s);
    }
    let done = wait_terminal(port, "r-disconnect").await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(
        std::fs::read_to_string(root.join("disc.txt"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    // While a long execution runs, snapshot/GET and another
    // execution still progress (PM/heartbeat path not blocked).
    http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-long", &["sleep", "3"], 5)),
    )
    .await;
    let (status, snap) = http(port, "GET", "/api/v1/factory/snapshot", Some("test-token"), None).await;
    assert_eq!(status, 200);
    assert_eq!(snap["shell"]["value"]["running"], 1);
    http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-parallel", &["echo", "parallel"], 5)),
    )
    .await;
    let done = wait_terminal(port, "r-parallel").await;
    assert_eq!(done["status"], "succeeded");
    let done = wait_terminal(port, "r-long").await;
    assert_eq!(done["status"], "succeeded");
    println!("PASS shell_disconnect_progress_and_closed_gate");
}

#[tokio::test]
async fn shell_closed_service_fails_closed_but_get_works() {
    let data = tmp("closed-data");
    let root = tmp("closed-root");
    let f = Factory::open(&data).await.unwrap();
    f.add_project(ProjectCreate {
        id: "p1".into(),
        name: "p1".into(),
        root: root.to_string_lossy().into_owned(),
        repository: None,
    })
    .await
    .unwrap();
    let shell = Arc::new(bridge_backend::executor::ShellService::new());
    shell.close();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let factory = f.clone();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router(ApiState {
                factory: Some(factory),
                token: Some("test-token".into()),
                telemetry: None,
                heartbeat: None,
                heartbeat_secs: 5,
                system: None,
                channel: Default::default(),
                shell,
                runtime: None,
            }),
        )
        .await;
    });
    let (status, _) = http(
        port,
        "POST",
        "/api/v1/shell/executions",
        Some("test-token"),
        Some(&body("r-closed", &["pwd"], 5)),
    )
    .await;
    assert_eq!(status, 503);
    assert!(f.shell_execution("r-closed").await.unwrap().is_none());
    let (status, _) = http(
        port,
        "GET",
        "/api/v1/shell/executions/r-closed",
        Some("test-token"),
        None,
    )
    .await;
    assert_eq!(status, 404);
    println!("PASS shell_closed_service_fails_closed_but_get_works");
}
