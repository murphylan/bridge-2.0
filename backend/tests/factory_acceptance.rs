use bridge_backend::api::{router, ApiState};
use bridge_backend::executor::agent_run;
use bridge_backend::factory::*;
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bridge0214-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}
fn proj(id: &str, root: &str) -> ProjectCreate {
    ProjectCreate {
        id: id.into(),
        name: id.into(),
        root: root.into(),
        repository: None,
    }
}
fn task(id: &str) -> TaskCreate {
    serde_json::from_value(serde_json::json!({"id": id, "title": id})).unwrap()
}
async fn serve(factory: Option<Factory>, token: Option<String>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router(ApiState {
                factory,
                token,
                telemetry: None,
                heartbeat: None,
                heartbeat_secs: 5,
                system: None,
                channel: Default::default(),
                shell: Default::default(),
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
) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let body = body.unwrap_or("");
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status: u16 = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, out)
}

#[tokio::test]
async fn t01_registration_persistence_and_shell_root() {
    let dir = tmp("t01");
    let f = Factory::open(&dir).await.unwrap();
    f.add_project(proj("bridge-2.0", "/tmp")).await.unwrap();
    assert!(matches!(
        f.add_project(proj("bridge-2.0", "/tmp")).await,
        Err(FactoryError::Conflict { .. })
    ));
    assert!(matches!(
        f.add_project(proj("other", "/tmp")).await,
        Err(FactoryError::Conflict { .. })
    ));
    let items = f
        .create("bridge-2.0", vec![task("BRIDGE-2-0001"), task("x.y-1")])
        .await
        .unwrap();
    assert_eq!(items.len(), 2);
    // duplicate in batch: whole batch rolled back
    assert!(f
        .create("bridge-2.0", vec![task("new-1"), task("BRIDGE-2-0001")])
        .await
        .is_err());
    assert!(matches!(
        f.get("new-1").await,
        Err(FactoryError::NotFound(_))
    ));
    assert!(matches!(
        f.create("nope", vec![task("z")]).await,
        Err(FactoryError::NotFound(_))
    ));
    let r = agent_run(&f, "bridge-2.0", &["pwd".into()], 5)
        .await
        .unwrap();
    assert!(r.stdout.contains("tmp"));
    f.close().await;
    let f2 = Factory::open(&dir).await.unwrap();
    let page = f2
        .list(TaskQuery {
            project_id: "bridge-2.0".into(),
            status: None,
            milestone_id: None,
            limit: Some(1),
            offset: Some(0),
        })
        .await
        .unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(f2.get("BRIDGE-2-0001").await.unwrap().task.revision, 1);
}

#[tokio::test]
async fn t02_dynamic_adjustments() {
    let f = Factory::open(&tmp("t02")).await.unwrap();
    f.add_project(proj("a", "/tmp")).await.unwrap();
    f.create("a", vec![task("one"), task("two")]).await.unwrap();
    let patch: TaskPatch = serde_json::from_value(
        serde_json::json!({"title":"renamed","priority":5,"assignee":"muse","milestoneId":"m1"}),
    )
    .unwrap();
    let d = f.update("one", 1, patch).await.unwrap();
    assert_eq!(d.task.title, "renamed");
    assert_eq!(d.task.revision, 2);
    for (rev, st) in [
        (2, "Completed"),
        (3, "Pending"),
        (4, "InProgress"),
        (5, "Cancelled"),
    ] {
        let p: TaskPatch = serde_json::from_value(
            serde_json::json!({"status": st, "resolutionNote": "merged into two"}),
        )
        .unwrap();
        let d = f.update("one", rev, p).await.unwrap();
        if st == "Completed" {
            assert!(d.task.completed_at.is_some());
        } else {
            assert!(d.task.completed_at.is_none());
        }
    }
    // split = new independent task; other task untouched
    f.create("a", vec![task("one-split")]).await.unwrap();
    assert_eq!(f.get("two").await.unwrap().task.revision, 1);
    assert!(matches!(
        f.list(TaskQuery {
            project_id: "unknown".into(),
            status: None,
            milestone_id: None,
            limit: None,
            offset: None
        })
        .await,
        Err(FactoryError::NotFound(_))
    ));
}

#[tokio::test]
async fn t03_checks_and_metrics() {
    let f = Factory::open(&tmp("t03")).await.unwrap();
    f.add_project(proj("a", "/tmp")).await.unwrap();
    let mut t = task("one");
    t.checks = vec![CheckCreate {
        id: "dor1".into(),
        kind: CheckKind::DoR,
        text: "design".into(),
        result: Some(CheckResult::Pass),
        evidence: Some("PR20".into()),
    }];
    f.create("a", vec![t, task("two")]).await.unwrap();
    // definition change clears old PASS
    let changes: Vec<CheckPatch> = serde_json::from_value(
        serde_json::json!([{"op":"upsert","id":"dor1","text":"design v2","result":"Pass"}]),
    )
    .unwrap();
    let d = f.update_check("one", 1, changes).await.unwrap();
    assert_eq!(d.checks[0].result, CheckResult::Pending);
    assert!(d.checks[0].evidence.is_none());
    // explicit null evidence vs omitted
    let changes: Vec<CheckPatch> = serde_json::from_value(
        serde_json::json!([{"op":"upsert","id":"dor1","result":"Pass","evidence":"ev"}]),
    )
    .unwrap();
    let d = f.update_check("one", 2, changes).await.unwrap();
    assert_eq!(d.checks[0].result, CheckResult::Pass);
    // invalid change rolls back revision too
    let changes: Vec<CheckPatch> =
        serde_json::from_value(serde_json::json!([{"op":"remove","id":"missing"}])).unwrap();
    assert!(f.update_check("one", 3, changes).await.is_err());
    assert_eq!(f.get("one").await.unwrap().task.revision, 3);
    let m = f.metrics("a", None).await.unwrap();
    assert_eq!(m.total, 2);
    assert_eq!(m.completion_rate, Some(0.0));
    assert_eq!(m.dor_ready_tasks, 1);
    assert_eq!(m.dor_unspecified_tasks, 1);
    assert_eq!(m.dor.pass, 1);
    // empty denominator -> null
    f.add_project(proj("b", "/usr")).await.unwrap();
    assert_eq!(f.metrics("b", None).await.unwrap().completion_rate, None);
}

#[tokio::test]
async fn t04_concurrency_auth_and_errors() {
    let f = Factory::open(&tmp("t04")).await.unwrap();
    f.add_project(proj("a", "/tmp")).await.unwrap();
    f.create("a", vec![task("one")]).await.unwrap();
    let p1: TaskPatch = serde_json::from_value(serde_json::json!({"title":"w1"})).unwrap();
    let p2: TaskPatch = serde_json::from_value(serde_json::json!({"title":"w2"})).unwrap();
    let (r1, r2) = tokio::join!(f.update("one", 1, p1), f.update("one", 1, p2));
    assert_eq!(
        [&r1, &r2].iter().filter(|r| r.is_ok()).count(),
        1,
        "{r1:?} {r2:?}"
    );
    assert_eq!(f.get("one").await.unwrap().task.revision, 2);
    let port = serve(Some(f.clone()), Some("secret".into())).await;
    assert_eq!(
        http(port, "GET", "/api/v1/projects", None, None).await.0,
        401
    );
    assert_eq!(
        http(port, "GET", "/api/v1/projects", Some("wrong"), None)
            .await
            .0,
        401
    );
    assert_eq!(
        http(port, "GET", "/api/v1/tasks/missing", Some("secret"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        http(port, "POST", "/api/v1/tasks", Some("secret"), Some("{bad"))
            .await
            .0,
        400
    );
    let (st, body) = http(port, "GET", "/api/v1/openapi.json", Some("secret"), None).await;
    assert_eq!(st, 200);
    assert!(body.contains("/api/v1/tasks"));
    assert!(body.contains("bearer"), "{body}");
    assert!(body.contains("Problem"));
    assert!(body.contains("projectId"));
    let doc: serde_json::Value =
        serde_json::from_str(body.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert!(doc["components"]["schemas"].get("Problem").is_some());
    assert!(doc["components"]["securitySchemes"].get("bearer").is_some());
    assert!(doc["paths"]["/api/v1/tasks/{id}"]["get"]["responses"]
        .get("404")
        .is_some());
    assert!(doc["paths"]["/api/v1/tasks/{id}"]["patch"]["responses"]
        .get("409")
        .is_some());
    assert!(
        doc["paths"]["/api/v1/tasks/{id}/checks"]["patch"]["responses"]
            .get("400")
            .is_some()
    );
    // invalid enum / unknown field -> 400 problem+json, not 422
    let (st, body) = http(
        port,
        "POST",
        "/api/v1/tasks",
        Some("secret"),
        Some(r#"{"projectId":"a","tasks":[{"id":"x","title":"t","status":"Bogus"}]}"#),
    )
    .await;
    assert_eq!(st, 400, "{body}");
    assert!(body.contains("application/problem+json"));
    let (st, _) = http(
        port,
        "GET",
        "/api/v1/tasks?projectId=a&status=Bogus",
        Some("secret"),
        None,
    )
    .await;
    assert_eq!(st, 400);
    let port2 = serve(Some(f), None).await;
    assert_eq!(
        http(port2, "GET", "/api/v1/projects", Some("x"), None)
            .await
            .0,
        503
    );
}

#[tokio::test]
async fn t05_real_agent_api_roundtrip() {
    let dir = tmp("t05");
    let f = Factory::open(&dir).await.unwrap();
    let port = serve(Some(f.clone()), Some("tok".into())).await;
    let (st, _) = http(
        port,
        "POST",
        "/api/v1/projects",
        Some("tok"),
        Some(r#"{"id":"demo","name":"Demo","root":"/tmp"}"#),
    )
    .await;
    assert_eq!(st, 201);
    let (st, body) = http(port, "POST", "/api/v1/tasks", Some("tok"), Some(r#"{"projectId":"demo","tasks":[{"id":"DEMO-1","title":"one","checks":[{"id":"d1","kind":"DoD","text":"done"}]},{"id":"DEMO-2","title":"two"}]}"#)).await;
    assert_eq!(st, 201, "{body}");
    let (st, body) = http(
        port,
        "PATCH",
        "/api/v1/tasks/DEMO-1",
        Some("tok"),
        Some(r#"{"revision":1,"patch":{"status":"Completed"}}"#),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    let (st, body) = http(
        port,
        "GET",
        "/api/v1/projects/demo/task-metrics",
        Some("tok"),
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert!(body.contains("\"completed\":1"), "{body}");
    f.close().await;
    let f2 = Factory::open(&dir).await.unwrap();
    assert_eq!(
        f2.get("DEMO-1").await.unwrap().task.status,
        TaskStatus::Completed
    );
}

#[tokio::test]
async fn t05b_isolated_main_lifecycle() {
    let dir = tmp("t05b");
    std::fs::create_dir_all(&dir).unwrap();
    let port = 18799u16;
    let cfg = dir.join("config.toml");
    std::fs::write(
        &cfg,
        format!("data_dir = \"{}\"\napi_port = {port}\n", dir.display()),
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_bridge-backend");
    for round in 0..2 {
        let mut child = tokio::process::Command::new(bin)
            .env("BRIDGE_CONFIG", &cfg)
            .env("BRIDGE_API_TOKEN", "tok")
            .env_remove("BRIDGE_RUNTIME")
            .env("BRIDGE_LOCK_FILE", dir.join("lock"))
            .spawn()
            .unwrap();
        let mut up = false;
        for _ in 0..50 {
            if tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
            {
                up = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        assert!(up, "main api did not bind round {round}");
        if round == 0 {
            let (st, _) = http(
                port,
                "POST",
                "/api/v1/projects",
                Some("tok"),
                Some(r#"{"id":"demo","name":"Demo","root":"/tmp"}"#),
            )
            .await;
            assert_eq!(st, 201);
            let (st, _) = http(
                port,
                "POST",
                "/api/v1/tasks",
                Some("tok"),
                Some(r#"{"projectId":"demo","tasks":[{"id":"DEMO-1","title":"one"}]}"#),
            )
            .await;
            assert_eq!(st, 201);
        } else {
            let (st, body) = http(port, "GET", "/api/v1/tasks/DEMO-1", Some("tok"), None).await;
            assert_eq!(st, 200, "{body}");
        }
        // SIGTERM: graceful shutdown must release listener promptly
        let pid = child.id().unwrap() as i32;
        unsafe { libc_kill(pid) };
        let done = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await;
        assert!(done.is_ok(), "main did not exit within 5s round {round}");
    }
}
unsafe fn libc_kill(pid: i32) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    kill(pid, 15);
}


// 0016 W01: exercise the public camelCase contract through the real router,
// not just a direct Factory call or a status-only request.
#[tokio::test]
async fn w01_snapshot_query_contract() {
    let f = Factory::open(&tmp("w01")).await.unwrap();
    f.add_project(proj("a", "/tmp")).await.unwrap();
    f.add_project(proj("b", "/usr")).await.unwrap();
    let first: TaskCreate = serde_json::from_value(serde_json::json!({
        "id":"one", "title":"One", "status":"InProgress", "milestoneId":"m1"
    })).unwrap();
    f.create("a", vec![first, task("two")]).await.unwrap();
    f.create("b", vec![task("foreign")]).await.unwrap();
    let port = serve(Some(f.clone()), Some("secret".into())).await;
    let (status, body) = http(
        port, "GET", "/api/v1/factory/snapshot?projectId=a&taskId=one",
        Some("secret"), None
    ).await;
    assert_eq!(status, 200, "{body}");
    let v: serde_json::Value =
        serde_json::from_str(body.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(v["selectedProjectId"], "a");
    assert_eq!(v["tasks"]["total"], 2);
    assert_eq!(v["taskMetrics"]["total"], 2);
    // TaskDetail serializes the Task fields at the top level via serde(flatten).
    assert_eq!(v["currentTask"]["id"], "one");
    assert_eq!(v["currentTask"]["projectId"], "a");
    assert!(v["currentTask"]["checks"].is_array());
    assert!(v["currentTask"].get("task").is_none());
    for url in [
        "/api/v1/factory/snapshot?projectId=missing",
        "/api/v1/factory/snapshot?projectId=a&taskId=foreign",
    ] {
        assert_eq!(http(port, "GET", url, Some("secret"), None).await.0, 404);
    }
    for url in [
        "/api/v1/factory/snapshot?taskId=one",
        "/api/v1/factory/snapshot?projectId=a&offset=-1",
        "/api/v1/factory/snapshot?project_id=a",
    ] {
        assert_eq!(http(port, "GET", url, Some("secret"), None).await.0, 400);
    }
    assert_eq!(http(port, "GET", "/api/v1/factory/snapshot?projectId=a", None, None).await.0, 401);
    let (status, body) = http(
        port, "GET", "/api/v1/projects/a/task-metrics?milestoneId=m1", Some("secret"), None
    ).await;
    assert_eq!(status, 200, "{body}");
    let m: serde_json::Value =
        serde_json::from_str(body.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(m["total"], 1);
    let (status, body) = http(port, "GET", "/api/v1/openapi.json", Some("secret"), None).await;
    assert_eq!(status, 200);
    let doc: serde_json::Value =
        serde_json::from_str(body.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(doc["paths"]["/api/v1/factory/snapshot"]["get"]["responses"].get("200").is_some());
}

#[tokio::test]
async fn t08_project_repository_patch() {
    let dir = tmp("t08");
    let f = Factory::open(&dir).await.unwrap();
    let before = f.add_project(proj("bridge-2", "/tmp")).await.unwrap();
    // legal completion, identity unchanged
    let p = f
        .patch_project_repository("bridge-2", Some("murphylan/bridge-2.0".into()))
        .await
        .unwrap();
    assert_eq!(p.repository.as_deref(), Some("murphylan/bridge-2.0"));
    assert_eq!((p.id, p.name, p.root, p.created_at), (before.id, before.name, before.root, before.created_at));
    // idempotent same value
    assert!(f.patch_project_repository("bridge-2", Some("murphylan/bridge-2.0".into())).await.is_ok());
    // different value conflicts, no overwrite
    assert!(matches!(
        f.patch_project_repository("bridge-2", Some("other/repo".into())).await,
        Err(FactoryError::Conflict { .. })
    ));
    assert_eq!(f.project("bridge-2").await.unwrap().repository.as_deref(), Some("murphylan/bridge-2.0"));
    // invalid / null / empty / URL / SSH rejected
    for bad in [None, Some("".into()), Some("  ".into()), Some("https://github.com/a/b".into()), Some("git@github.com:a/b".into()), Some("a".into()), Some("a/b/c".into()), Some("murphylan/bridge-2.0.git".into()), Some("murphylan-/bridge-2.0".into())] {
        assert!(matches!(f.patch_project_repository("bridge-2", bad).await, Err(FactoryError::Invalid(_))));
    }
    assert_eq!(f.project("bridge-2").await.unwrap().repository.as_deref(), Some("murphylan/bridge-2.0"));
    // missing project
    assert!(matches!(
        f.patch_project_repository("missing", Some("a/b".into())).await,
        Err(FactoryError::NotFound(_))
    ));
    // HTTP mapping + auth preserved
    let port = serve(Some(f), Some("secret".into())).await;
    assert_eq!(http(port, "PATCH", "/api/v1/projects/bridge-2", None, Some("{\"repository\":\"murphylan/bridge-2.0\"}")).await.0, 401);
    assert_eq!(http(port, "PATCH", "/api/v1/projects/bridge-2", Some("secret"), Some("{\"repository\":\"murphylan/bridge-2.0\"}")).await.0, 200);
    assert_eq!(http(port, "PATCH", "/api/v1/projects/bridge-2", Some("secret"), Some("{\"repository\":\"other/repo\"}")).await.0, 409);
    assert_eq!(http(port, "PATCH", "/api/v1/projects/bridge-2", Some("secret"), Some("{\"repository\":null}")).await.0, 400);
    assert_eq!(http(port, "PATCH", "/api/v1/projects/missing", Some("secret"), Some("{\"repository\":\"a/b\"}")).await.0, 404);
}
