//! REST task/project API (0214): auth + DTO + Factory mapping only.
use crate::factory::*;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use utoipa::OpenApi;

#[derive(Clone)]
pub struct ApiState {
    pub factory: Option<Factory>,
    pub token: Option<String>,
    pub telemetry: Option<std::sync::Arc<crate::telemetry::Telemetry>>,
    pub heartbeat: Option<std::sync::Arc<crate::heartbeat::Heartbeat>>,
    pub heartbeat_secs: u64,
    pub system: Option<std::sync::Arc<crate::system::SystemSampler>>,
    /// Issue42: controlled clear-only reference to the existing
    /// connected Channel instance, filled when runtime connects.
    pub channel:
        std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<crate::channel::Channel>>>>,
    pub runtime: Option<std::sync::Arc<crate::runtime::Runtime>>,
    /// Issue44: shell execution gate (concurrency + shutdown).
    pub shell: std::sync::Arc<crate::executor::ShellService>,
}

#[derive(OpenApi)]
#[openapi(
    paths(
        create_project,
        patch_project,
        list_projects,
        create_tasks,
        list_tasks,
        get_task,
        patch_task,
        patch_checks,
        task_metrics,
        factory_snapshot,
        pm_get,
        pm_patch,
        clear_pending,
        shell_create,
        shell_get
    ),
    components(schemas(
        Problem,
        Project,
        ProjectCreate,
        ProjectPatch,
        Task,
        TaskDetail,
        TaskCheck,
        CheckCreate,
        TaskCreate,
        TaskPatch,
        CheckPatch,
        TaskPage,
        TaskMetrics,
        CheckMetrics,
        TaskStatus,
        CheckKind,
        CheckResult,
        CreateTasksRequest,
        PatchTaskRequest,
        PatchChecksRequest,
        ItemsProject,
        ItemsTaskDetail,
        PmPatch,
        PmStatus,
        ClearRequest,
        ShellCreateRequest,
        ShellExecution,
        crate::channel::ClearReport,
        crate::channel::ClearDirection
    )),
    info(title = "Bridge 2.0 Task API", version = "0.1.0"), security(("bearer" = [])), modifiers(&SecurityAddon)
)]
struct ApiDoc;

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    #[serde(rename = "type")]
    pub type_: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub code: String,
    pub instance: String,
    pub current_revision: Option<i64>,
    pub conflicting_id: Option<String>,
}
struct SecurityAddon;
impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            utoipa::openapi::security::SecurityScheme::Http(
                utoipa::openapi::security::HttpBuilder::new()
                    .scheme(utoipa::openapi::security::HttpAuthScheme::Bearer)
                    .build(),
            ),
        );
    }
}
#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ItemsProject {
    pub items: Vec<Project>,
}
#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ItemsTaskDetail {
    pub items: Vec<TaskDetail>,
}
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateTasksRequest {
    pub project_id: String,
    pub tasks: Vec<TaskCreate>,
}
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchTaskRequest {
    pub revision: i64,
    pub patch: TaskPatch,
}
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchChecksRequest {
    pub revision: i64,
    pub changes: Vec<CheckPatch>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetricsQuery {
    #[serde(default)]
    milestone_id: Option<String>,
}

pub struct ApiJson<T>(pub T);
impl<S, T> FromRequest<S> for ApiJson<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = Response;
    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(ApiJson(v)),
            Err(e) => {
                let status = e.status();
                if status == StatusCode::PAYLOAD_TOO_LARGE {
                    Err(problem(
                        status,
                        "too_large",
                        "body exceeds 256KiB".into(),
                        None,
                    ))
                } else {
                    Err(problem(
                        StatusCode::BAD_REQUEST,
                        "invalid",
                        "invalid JSON body".into(),
                        None,
                    ))
                }
            }
        }
    }
}
pub struct ApiQuery<T>(pub T);
impl<S, T> FromRequestParts<S> for ApiQuery<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(v)) => Ok(ApiQuery(v)),
            Err(_) => Err(problem(
                StatusCode::BAD_REQUEST,
                "invalid",
                "invalid query".into(),
                None,
            )),
        }
    }
}
fn problem(
    status: StatusCode,
    code: &str,
    detail: String,
    extra: Option<serde_json::Value>,
) -> Response {
    let mut body = json!({"type":"about:blank","title":status.canonical_reason().unwrap_or("Error"),"status":status.as_u16(),"detail":detail,"code":code,"instance":""});
    if let Some(e) = extra {
        if let (Some(o), Some(x)) = (body.as_object_mut(), e.as_object()) {
            for (k, v) in x {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    (
        status,
        [(header::CONTENT_TYPE, "application/problem+json")],
        Json(body),
    )
        .into_response()
}
fn map_err(e: FactoryError) -> Response {
    match e {
        FactoryError::Invalid(s) => problem(StatusCode::BAD_REQUEST, "invalid", s, None),
        FactoryError::NotFound(s) => problem(StatusCode::NOT_FOUND, "not_found", s, None),
        FactoryError::Conflict {
            detail,
            current_revision,
            conflicting_id,
        } => problem(
            StatusCode::CONFLICT,
            "conflict",
            detail,
            Some(json!({"currentRevision": current_revision, "conflictingId": conflicting_id})),
        ),
        FactoryError::Unavailable(_) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "service unavailable".into(),
            None,
        ),
        FactoryError::Internal(_) => problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal error".into(),
            None,
        ),
    }
}
fn factory(st: &ApiState) -> Result<Factory, Response> {
    st.factory.clone().ok_or_else(|| {
        problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "task API unavailable".into(),
            None,
        )
    })
}
async fn auth(State(st): State<ApiState>, req: Request, next: Next) -> Response {
    let Some(token) = st.token.as_ref().filter(|t| !t.is_empty()) else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "task API token not configured".into(),
            None,
        );
    };
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v == format!("Bearer {token}"))
        .unwrap_or(false);
    if !ok {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "invalid bearer token".into(),
            None,
        );
    }
    next.run(req).await
}

#[utoipa::path(post, path="/api/v1/projects", request_body=ProjectCreate, responses((status=201, body=Project),(status=400, body=Problem),(status=401, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn create_project(
    State(st): State<ApiState>,
    ApiJson(body): ApiJson<ProjectCreate>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.add_project(body).await {
        Ok(p) => (StatusCode::CREATED, Json(p)).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(patch, path="/api/v1/projects/{id}", params(("id"=String,Path)), request_body=ProjectPatch, responses((status=200, body=Project),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn patch_project(
    State(st): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<ProjectPatch>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.patch_project_repository(&id, body.repository).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(get, path="/api/v1/projects", responses((status=200, body=ItemsProject),(status=401, body=Problem),(status=503, body=Problem)))]
async fn list_projects(State(st): State<ApiState>) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.projects().await {
        Ok(items) => Json(ItemsProject { items }).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(post, path="/api/v1/tasks", request_body=CreateTasksRequest, responses((status=201, body=ItemsTaskDetail),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn create_tasks(
    State(st): State<ApiState>,
    ApiJson(body): ApiJson<CreateTasksRequest>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.create(&body.project_id, body.tasks).await {
        Ok(items) => (StatusCode::CREATED, Json(ItemsTaskDetail { items })).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(get, path="/api/v1/tasks", params(("projectId"=String,Query),("status"=Option<TaskStatus>,Query),("milestoneId"=Option<String>,Query),("limit"=Option<i64>,Query),("offset"=Option<i64>,Query)), responses((status=200, body=TaskPage),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=503, body=Problem)))]
async fn list_tasks(State(st): State<ApiState>, ApiQuery(q): ApiQuery<TaskQuery>) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.list(q).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(get, path="/api/v1/tasks/{id}", params(("id"=String,Path)), responses((status=200, body=TaskDetail),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn get_task(State(st): State<ApiState>, Path(id): Path<String>) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.get(&id).await {
        Ok(d) => Json(d).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(patch, path="/api/v1/tasks/{id}", params(("id"=String,Path)), request_body=PatchTaskRequest, responses((status=200, body=TaskDetail),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn patch_task(
    State(st): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PatchTaskRequest>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.update(&id, body.revision, body.patch).await {
        Ok(d) => Json(d).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(patch, path="/api/v1/tasks/{id}/checks", params(("id"=String,Path)), request_body=PatchChecksRequest, responses((status=200, body=TaskDetail),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=413, body=Problem),(status=503, body=Problem)))]
async fn patch_checks(
    State(st): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PatchChecksRequest>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.update_check(&id, body.revision, body.changes).await {
        Ok(d) => Json(d).into_response(),
        Err(e) => map_err(e),
    }
}
#[utoipa::path(get, path="/api/v1/projects/{id}/task-metrics", params(("id"=String,Path),("milestoneId"=Option<String>,Query)), responses((status=200, body=TaskMetrics),(status=401, body=Problem),(status=404, body=Problem),(status=503, body=Problem)))]
async fn task_metrics(
    State(st): State<ApiState>,
    Path(id): Path<String>,
    ApiQuery(q): ApiQuery<MetricsQuery>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.metrics(&id, q.milestone_id.as_deref()).await {
        Ok(m) => Json(m).into_response(),
        Err(e) => map_err(e),
    }
}
async fn openapi() -> Response {
    Json(ApiDoc::openapi()).into_response()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotQuery {
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub after_epoch: Option<String>,
    pub after_seq: Option<u64>,
    pub offset: Option<i64>,
}
fn sample(
    state: &str,
    at: Option<i64>,
    source: &str,
    value: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({"state":state,"sampledAtMs":at,"source":source,"value":value})
}
// Only the chosen project's own knowledge file may contribute metadata.
fn knowledge_sample(project: Option<&Project>, now: i64) -> serde_json::Value {
    let unavailable = || sample("unavailable", None, "knowledge", serde_json::Value::Null);
    let Some(project) = project else { return unavailable(); };
    let Ok(root) = std::fs::canonicalize(&project.root) else { return unavailable(); };
    let knowledge = root.join("bridge").join("KNOWLEDGE.md");
    let resolved = match std::fs::canonicalize(&knowledge) {
        Ok(path) if path.starts_with(&root) => path,
        Ok(_) => return unavailable(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return sample("fresh", Some(now), "knowledge", json!({"exists":false,"modifiedAtMs":null}));
        }
        Err(_) => return unavailable(),
    };
    let Ok(meta) = std::fs::metadata(resolved) else { return unavailable(); };
    if !meta.is_file() { return unavailable(); }
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
    sample("fresh", Some(now), "knowledge", json!({"exists":true,"modifiedAtMs":modified}))
}
#[utoipa::path(get, path="/api/v1/factory/snapshot", params(("projectId"=Option<String>,Query),("taskId"=Option<String>,Query),("afterEpoch"=Option<String>,Query),("afterSeq"=Option<u64>,Query),("offset"=Option<i64>,Query)), responses((status=200, body=serde_json::Value),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=503, body=Problem)))]
async fn factory_snapshot(
    State(st): State<ApiState>,
    ApiQuery(q): ApiQuery<SnapshotQuery>,
) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    let now = crate::telemetry::now_ms();
    let projects = match f.projects().await {
        Ok(p) => p,
        Err(e) => return map_err(e),
    };
    if q.task_id.is_some() && q.project_id.is_none() || q.offset.is_some_and(|n| n < 0) {
        return problem(StatusCode::BAD_REQUEST, "invalid", "taskId requires projectId; offset must be nonnegative".into(), None);
    }
    let selected = q.project_id.clone();
    let mut tasks = serde_json::Value::Null;
    let mut metrics = serde_json::Value::Null;
    let mut recommended = serde_json::Value::Null;
    let mut current = serde_json::Value::Null;
    let mut active = serde_json::Value::Null;
    if let Some(pid) = &selected {
        if !projects.iter().any(|p| &p.id == pid) {
            return problem(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("project {pid}"),
                None,
            );
        }
        match f
            .list(crate::factory::TaskQuery {
                project_id: pid.clone(),
                status: None,
                milestone_id: None,
                limit: Some(200),
                offset: q.offset,
            })
            .await
        {
            Ok(p) => tasks = serde_json::to_value(p).unwrap_or_default(),
            Err(e) => return map_err(e),
        }
        match f.metrics(pid, None).await {
            Ok(m) => metrics = serde_json::to_value(m).unwrap_or_default(),
            Err(e) => return map_err(e),
        }
        recommended = match f.recommended_pending(pid).await {
            Ok(id) => serde_json::json!(id),
            Err(e) => return map_err(e),
        };
        // activeTask: real InProgress projection, independent of taskId/pagination.
        let active_id = match f
            .list(crate::factory::TaskQuery {
                project_id: pid.clone(),
                status: Some(crate::factory::TaskStatus::InProgress),
                milestone_id: None,
                limit: Some(1),
                offset: Some(0),
            })
            .await
        {
            Ok(p) => p.items.first().map(|t| t.id.clone()),
            Err(e) => return map_err(e),
        };
        if let Some(id) = &active_id {
            match f.get(id).await {
                Ok(d) => {
                    if &d.task.project_id != pid {
                        return problem(
                            StatusCode::NOT_FOUND,
                            "not_found",
                            format!("task {id}"),
                            None,
                        );
                    }
                    active = serde_json::to_value(d).unwrap_or_default();
                }
                Err(e) => return map_err(e),
            }
        }
        // currentTask compat: selected detail, else activeTask; same ID reuses.
        match &q.task_id {
            None => current = active.clone(),
            Some(id) if Some(id) == active_id.as_ref() => current = active.clone(),
            Some(id) => match f.get(id).await {
                Ok(d) => {
                    if &d.task.project_id != pid {
                        return problem(
                            StatusCode::NOT_FOUND,
                            "not_found",
                            format!("task {id}"),
                            None,
                        );
                    }
                    current = serde_json::to_value(d).unwrap_or_default();
                }
                Err(e) => return map_err(e),
            },
        }
    }
    let (epoch, started, cursor, gap, events, recent, counts, na, nd, alerts, nudge_status, recovery_status) = match &st.telemetry
    {
        Some(t) => {
            let after = if q.after_epoch.as_deref() == Some(t.epoch.as_str()) {
                q.after_seq
            } else {
                None
            };
            let (c, g, e, r, ct, na, nd, al) = t.snapshot(after);
            // 0118 read-only projection of existing runtime state.
            let (nudge_status, recovery_status) = t.status_projection();
            (t.epoch.clone(), t.started_at_ms, c, g, e, r, ct, na, nd, al,
             Some(nudge_status), Some(recovery_status))
        }
        None => (
            "none".into(),
            now,
            0,
            false,
            vec![],
            vec![],
            std::collections::HashMap::new(),
            0,
            0,
            vec![],
            None,
            None,
        ),
    };
    let hb = match &st.heartbeat {
        Some(h) => {
            let s = h.status();
            sample(
                if s.running { "fresh" } else { "stale" },
                Some(now),
                "heartbeat",
                serde_json::json!({"running":s.running,"sequence":s.sequence,"periodSecs":st.heartbeat_secs,"lastTickAgoMs":s.last_tick_at.map(|i|i.elapsed().as_millis() as i64)}),
            )
        }
        None => sample("unavailable", None, "heartbeat", serde_json::Value::Null),
    };
    let sys = match &st.system {
        Some(s) => {
            let v = s.sample();
            sample(
                "fresh",
                Some(v.sampled_at_ms),
                "system",
                serde_json::to_value(v).unwrap_or_default(),
            )
        }
        None => sample("unavailable", None, "system", serde_json::Value::Null),
    };
    let counts_json = serde_json::to_value(&counts).unwrap_or_default();
    let knowledge = knowledge_sample(projects.iter().find(|p| selected.as_ref() == Some(&p.id)), now);
    let runtime_active = std::env::var("BRIDGE_RUNTIME").as_deref() == Ok("1");
    let max_age_ms = (st.heartbeat_secs.saturating_mul(3).saturating_mul(1000)).min(i64::MAX as u64) as i64;
    let poll_sample = |channel: bool| {
        let last = counts.values().filter_map(|c| if channel { c.channel_at_ms } else { c.last_observed_ms }).max();
        let complete = ["gpt", "muse"].iter().all(|id| counts.get(*id).is_some_and(|c| {
            let valid = if channel { c.channel_ok } else { c.agent_valid };
            let observed = if channel { c.channel_at_ms } else { c.last_observed_ms };
            valid == Some(true) && observed.is_some_and(|at| now.saturating_sub(at) <= max_age_ms)
        }));
        let state = if !runtime_active { "off" } else if complete { "fresh" } else if last.is_some() { "stale" } else { "unavailable" };
        sample(state, last, "telemetry", if last.is_some() { counts_json.clone() } else { serde_json::Value::Null })
    };
    let agents = poll_sample(false);
    let channel = poll_sample(true);
    let observed = runtime_active && !counts.is_empty();
    let comm = sample(if !runtime_active { "off" } else if observed { "fresh" } else { "unavailable" },
        if observed { Some(now) } else { None }, "telemetry",
        if observed { json!({"counts":counts_json,"nudgeAttempts":na,"nudgeDelivered":nd,"sinceStartedAtMs":started}) } else { serde_json::Value::Null });
    // 0118: nudge/recovery samples mirror existing runtime state;
    // unavailable (never fabricated) without telemetry/runtime.
    let nudge_sample = match &nudge_status {
        // F03: keep the real observation time; never fabricate
        // `now`. Uninitialized projection is unavailable (grey).
        Some(n) if runtime_active && n.updated_at_ms.is_some() =>
            // Reuse the existing sample validity window
            // (3 heartbeat periods); long-unupdated projection
            // is stale, never indefinitely fresh.
            sample(if n.updated_at_ms.is_some_and(|at| now.saturating_sub(at) <= max_age_ms) { "fresh" } else { "stale" },
            n.updated_at_ms, "telemetry",
            serde_json::to_value(n).unwrap_or_default()),
        _ => sample(if runtime_active { "unavailable" } else { "off" },
            None, "telemetry", serde_json::Value::Null),
    };
    let recovery_sample = match &recovery_status {
        Some(r) if runtime_active => sample("fresh", Some(now),
            "telemetry", serde_json::to_value(r).unwrap_or_default()),
        _ => sample(if runtime_active { "unavailable" } else { "off" },
            None, "telemetry", serde_json::Value::Null),
    };
    Json(serde_json::json!({
  "generatedAtMs":now,"epoch":epoch,"startedAtMs":started,"eventCursor":cursor,"cursorGap":gap,
  "projects":projects,"selectedProjectId":selected,"tasks":tasks,"taskMetrics":metrics,
  "recommendedTaskId":recommended,"currentTask":current,"activeTask":active,"heartbeat":hb,
  "agents":agents,
  "patrol":agents,
  "channel":channel,
  "communication":comm,
  "nudge":nudge_sample,
  "recovery":recovery_sample,
  "shell":shell_sample(&st, now).await,
  "skill":sample("unavailable",None,"skill",serde_json::Value::Null),
  "knowledge":knowledge,
  "system":sys,"alerts":alerts,"events":events,"recentCommunications":recent,
  "collaboration":{"desired":if crate::collaboration::is_stopped(){"stopped"}else{"running"},"effective":crate::collaboration::effective(),"inFlight":crate::collaboration::in_flight()},"version":env!("CARGO_PKG_VERSION"),"pid":std::process::id(),"uptimeMs":now-started
 })).into_response()
}

pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/projects", post(create_project).get(list_projects))
        .route("/api/v1/projects/{id}", patch(patch_project))
        .route("/api/v1/tasks", post(create_tasks).get(list_tasks))
        .route("/api/v1/tasks/{id}", get(get_task).patch(patch_task))
        .route("/api/v1/tasks/{id}/checks", patch(patch_checks))
        .route("/api/v1/projects/{id}/task-metrics", get(task_metrics))
        .route("/api/v1/factory/snapshot", get(factory_snapshot))
        .route("/api/v1/settings/pm", get(pm_get).patch(pm_patch))
        .route("/api/v1/collaboration", get(collab_get).post(collab_post))
        .route("/api/v1/channel/clear-pending", post(clear_pending))
        .route("/api/v1/shell/executions", post(shell_create))
        .route("/api/v1/shell/executions/{requestId}", get(shell_get))
        .route("/api/v1/openapi.json", get(openapi))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state)
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PmPatch {
    nudge_enabled: bool,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
struct PmStatus {
    available: bool,
    saved_nudge_enabled: Option<bool>,
    effective_nudge_enabled: Option<bool>,
    runtime_state: String,
    restart_required: Option<bool>,
}

fn pm_status(saved: Option<bool>, runtime: Option<&str>, nudge: Option<&str>, observed: bool) -> PmStatus {
    // Boot flags describe the applied mode only when the runtime is observed.
    // Never interpret a missing/invalid environment variable as false.
    let (runtime_state, effective) = match (runtime, nudge, observed) {
        (Some("0"), _, _) => ("off", None),
        (Some("1"), Some("1"), true) => ("observed", Some(true)),
        (Some("1"), Some("0"), true) => ("observed", Some(false)),
        _ => ("unknown", None),
    };
    PmStatus {
        available: saved.is_some(),
        saved_nudge_enabled: saved,
        effective_nudge_enabled: effective,
        runtime_state: runtime_state.into(),
        restart_required: saved.zip(effective).map(|(s, e)| s != e),
    }
}

fn current_pm_status(st: &ApiState, saved: Option<bool>) -> PmStatus {
    let runtime = std::env::var("BRIDGE_RUNTIME").ok();
    let nudge = std::env::var("BRIDGE_PM_NUDGE").ok();
    let now = crate::telemetry::now_ms();
    let max_age = st.heartbeat_secs.saturating_mul(3000).min(i64::MAX as u64) as i64;
    let observed = st.telemetry.as_ref().is_some_and(|t| {
        let (_, _, _, _, counts, _, _, _) = t.snapshot(None);
        counts.values().any(|c| c.patrol_rounds > 0 &&
            c.last_observed_ms.is_some_and(|at| at <= now && now.saturating_sub(at) <= max_age))
    });
    pm_status(saved, runtime.as_deref(), nudge.as_deref(), observed)
}

fn pm_response(st: &ApiState, saved: Option<bool>) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(current_pm_status(st, saved))).into_response()
}

#[utoipa::path(get, path="/api/v1/settings/pm", responses((status=200, body=PmStatus),(status=401, body=Problem),(status=503, body=Problem)))]
async fn pm_get(State(st): State<ApiState>) -> Response {
    let saved = tokio::task::spawn_blocking(crate::config::saved_nudge_enabled).await
        .ok().and_then(Result::ok);
    pm_response(&st, saved)
}

#[utoipa::path(patch, path="/api/v1/settings/pm", request_body=PmPatch, responses((status=200, body=PmStatus),(status=400, body=Problem),(status=401, body=Problem),(status=409, body=Problem),(status=503, body=Problem)))]
async fn pm_patch(State(st): State<ApiState>, ApiJson(body): ApiJson<PmPatch>) -> Response {
    let requested = body.nudge_enabled;
    let result = tokio::task::spawn_blocking(move || {
        crate::config::save_nudge_enabled(requested)?;
        crate::config::saved_nudge_enabled()
    }).await;
    match result {
        Ok(Ok(saved)) if saved == requested => pm_response(&st, Some(saved)),
        Ok(Ok(_)) => problem(StatusCode::CONFLICT, "conflict", "PM configuration changed".into(), None),
        Ok(Err(crate::config::ConfigError::Invalid(message))) if message == "configuration conflict" =>
            problem(StatusCode::CONFLICT, "conflict", "PM configuration changed or busy".into(), None),
        _ => problem(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "PM configuration could not be confirmed; reload before retrying".into(), None),
    }
}


#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CollabPost { action: String }
fn collab_json() -> Response {
    let stopped = crate::collaboration::is_stopped();
    ([(header::CACHE_CONTROL, "no-store")], Json(serde_json::json!({
        "desired": if stopped {"stopped"} else {"running"},
        "effective": crate::collaboration::effective(),
        "inFlight": crate::collaboration::in_flight(),
    }))).into_response()
}
async fn collab_get(State(_st): State<ApiState>) -> Response { collab_json() }
async fn collab_post(State(_st): State<ApiState>, ApiJson(body): ApiJson<CollabPost>) -> Response {
    let stopped = match body.action.as_str() {
        "stop" => true, "start" => false,
        _ => return problem(StatusCode::BAD_REQUEST, "invalid", "action must be start or stop".into(), None),
    };
    let result = tokio::task::spawn_blocking(move || {
        let cfg = crate::config::Config::load_effective().map_err(|e| e.to_string())?;
        crate::collaboration::set(&cfg.data_dir, stopped).map_err(|e| e.to_string())
    }).await;
    match result {
        Ok(Ok(_)) => collab_json(),
        _ => problem(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "collaboration state could not be persisted".into(), None),
    }
}
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClearRequest {
    confirm: bool,
}

/// Issue42: one explicit confirmation clears both directions'
/// provably untaken pending messages. No subject/stream/path
/// parameters; bearer auth and strict JSON as elsewhere. Busy and
/// refused are explicit 409 with the zero-delete report; partial
/// and unknown are reported as-is, never as success, never retried.
#[utoipa::path(post, path="/api/v1/channel/clear-pending", request_body=ClearRequest, responses((status=200, body=crate::channel::ClearReport),(status=400, body=Problem),(status=401, body=Problem),(status=409, body=crate::channel::ClearReport),(status=503, body=Problem)))]
async fn clear_pending(State(st): State<ApiState>, ApiJson(body): ApiJson<ClearRequest>) -> Response {
    if !body.confirm {
        return problem(
            StatusCode::BAD_REQUEST,
            "invalid",
            "explicit confirmation required".into(),
            None,
        );
    }
    let channel = st.channel.read().expect("channel slot").clone();
    let Some(channel) = channel else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "message channel unavailable".into(),
            None,
        );
    };
    // G2 fail closed: without the Runtime reference local
    // taken/in-flight state cannot be verified; zero delete.
    let Some(runtime) = st.runtime.clone() else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "runtime state unavailable".into(),
            None,
        );
    };
    if runtime.max_local_seq("gpt").is_none() {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "runtime state unavailable".into(),
            None,
        );
    }
    let (r1, r2, r3, r4) = (
        runtime.clone(),
        runtime.clone(),
        runtime.clone(),
        runtime.clone(),
    );
    let report = channel
        .clear_pending(crate::channel::ClearHooks {
            local_max: std::sync::Arc::new(move |t: &str| r1.max_local_seq(t)),
            record_intent: std::sync::Arc::new(move |t, seq, stream, created| {
                r2.record_clear_intent(t, seq, stream, created)
            }),
            resolve_intent: std::sync::Arc::new(move |t, seq, stream, created| {
                r3.resolve_clear_intent(t, seq, stream, created)
            }),
            pending_intents: std::sync::Arc::new(move || r4.pending_clear_intents()),
        })
        .await;
    let status = match report.status.as_str() {
        "busy" | "refused" => StatusCode::CONFLICT,
        _ => StatusCode::OK,
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(report),
    )
        .into_response()
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShellCreateRequest {
    request_id: String,
    project_id: String,
    argv: Vec<String>,
    timeout_secs: u64,
    target: String,
}

fn shell_response(status: StatusCode, execution: &ShellExecution) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(execution.clone()),
    )
        .into_response()
}

/// Issue44 R02: formal Agent -> loopback REST -> Rust executor entry.
/// Bearer auth and strict JSON as elsewhere; the server binds
/// loopback only. No cwd/env/command-path fields exist to abuse.
/// POST claims the requestId atomically in SQLite before spawning;
/// the same ID never executes twice. 202 is not success: GET the
/// same ID for the authoritative terminal result.
#[utoipa::path(post, path="/api/v1/shell/executions", request_body=ShellCreateRequest, responses((status=202, body=ShellExecution),(status=400, body=Problem),(status=401, body=Problem),(status=404, body=Problem),(status=409, body=Problem),(status=429, body=Problem),(status=503, body=Problem)))]
async fn shell_create(State(st): State<ApiState>, ApiJson(body): ApiJson<ShellCreateRequest>) -> Response {
    let invalid = |detail: &str| {
        problem(
            StatusCode::BAD_REQUEST,
            "invalid",
            detail.into(),
            None,
        )
    };
    if body.request_id.is_empty()
        || body.request_id.len() > 128
        || !body
            .request_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return invalid("requestId must be 1..=128 chars of [A-Za-z0-9._-]");
    }
    if body.argv.is_empty()
        || body.argv.len() > 64
        || body.argv[0].is_empty()
        || body.argv.iter().any(|a| a.len() > 4096)
    {
        return invalid("argv must be 1..=64 strings, first non-empty, each <=4096 chars");
    }
    if body.timeout_secs == 0 || body.timeout_secs > crate::executor::MAX_TIMEOUT_SECS {
        return invalid("timeoutSecs out of range");
    }
    if body.target != "gpt" && body.target != "muse" {
        return invalid("target must be gpt or muse");
    }
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    let project = match f.project(&body.project_id).await {
        Ok(p) => p,
        Err(e) => return map_err(e),
    };
    if let Err(e) = crate::executor::validate(&body.argv) {
        return invalid(&e);
    }
    let root = std::path::PathBuf::from(&project.root);
    match root.canonicalize() {
        Ok(c) if c.is_dir() => {}
        _ => return invalid("registered project root is not a valid directory"),
    }
    if !st.shell.accepting() {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "shell executor shutting down".into(),
            None,
        );
    }
    let Some(permit) = st.shell.try_acquire() else {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "shell executor busy".into(),
            None,
        );
    };
    // Claim -> execute -> finish -> notify runs in one controlled
    // independent task: HTTP disconnect/cancellation at any point
    // (including during claim commit) cannot leave a running row
    // without an owner, and never re-executes.
    enum ClaimOutcome {
        Accepted(ShellExecution),
        Conflict,
        Closed,
        Failed(String),
    }
    let (tx, rx) = tokio::sync::oneshot::channel::<ClaimOutcome>();
    let channel_slot = st.channel.clone();
    let shell = st.shell.clone();
    let shutdown = st.shell.shutdown.clone();
    let request_id = body.request_id.clone();
    let project_id = body.project_id.clone();
    let argv = body.argv.clone();
    let target = body.target.clone();
    let timeout_secs = body.timeout_secs;
    tokio::spawn(async move {
        let _permit = permit;
        let Some(gate) = shell.claim_gate().await else {
            let _ = tx.send(ClaimOutcome::Closed);
            return;
        };
        let claim = f
            .claim_shell_execution(
                &request_id,
                &project_id,
                &argv,
                timeout_secs as i64,
                &target,
            )
            .await;
        drop(gate);
        let execution = match claim {
            Ok(ShellClaim::Conflict) => {
                let _ = tx.send(ClaimOutcome::Conflict);
                return;
            }
            Ok(ShellClaim::Existing(existing)) => {
                let _ = tx.send(ClaimOutcome::Accepted(existing));
                return;
            }
            Ok(ShellClaim::Claimed(created)) => {
                let _ = tx.send(ClaimOutcome::Accepted(created.clone()));
                created
            }
            Err(e) => {
                let _ = tx.send(ClaimOutcome::Failed(e.to_string()));
                return;
            }
        };
        let result = crate::executor::agent_run_cancellable(
            &f,
            &project_id,
            &argv,
            timeout_secs,
            Some(shutdown),
        )
        .await;
        let mut result = match result {
            Ok(r) => r,
            Err(e) => crate::executor::ExecResult {
                status: "unknown".into(),
                exit_code: None,
                signal: None,
                stdout: String::new(),
                stderr: e,
                stdout_truncated: false,
                stderr_truncated: false,
                duration_ms: 0,
            },
        };
        if let Err(e) = f.finish_shell_execution(&request_id, &result).await {
            // Result persistence failed: record unknown honestly,
            // never report success, never re-run.
            eprintln!("shell execution {request_id} result persist failed: {e}");
            let reason = format!("result persist failed: {e}");
            if let Err(e2) = f.mark_shell_unknown(&request_id, &reason).await {
                eprintln!("shell execution {request_id} mark unknown failed: {e2}");
                return;
            }
            result.status = "unknown".into();
            result.exit_code = None;
            result.stderr = reason;
        }
        // One brief receipt via the existing Channel instance after
        // the terminal result is durable. PubAck means broker
        // queued, not Agent delivered; any publish error may mean
        // the ack was lost, so it is unknown and never resent.
        let channel = channel_slot.read().expect("channel slot").clone();
        let notify = match channel {
            None => "unavailable",
            Some(ch) => {
                let receipt = format!(
                    "[Bridge Shell Executor] requestId={} status={} exitCode={} durationMs={} project={} command={} Detail: GET /api/v1/shell/executions/{}",
                    request_id,
                    result.status,
                    result
                        .exit_code
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "null".into()),
                    result.duration_ms,
                    execution.project_id,
                    argv[0],
                    request_id,
                );
                match ch.publish_from(&target, &receipt, "executor").await {
                    Ok(()) => "queued",
                    Err(e) => {
                        eprintln!(
                            "shell execution {request_id} receipt publish unknown: {e}"
                        );
                        "unknown"
                    }
                }
            }
        };
        if let Err(e) = f.set_shell_notify(&request_id, notify).await {
            eprintln!("shell execution {request_id} notify persist failed: {e}");
        }
    });
    match rx.await {
        Ok(ClaimOutcome::Accepted(execution)) => {
            shell_response(StatusCode::ACCEPTED, &execution)
        }
        Ok(ClaimOutcome::Conflict) => problem(
            StatusCode::CONFLICT,
            "conflict",
            "requestId already used with different input".into(),
            None,
        ),
        Ok(ClaimOutcome::Closed) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "shell executor shutting down".into(),
            None,
        ),
        Ok(ClaimOutcome::Failed(detail)) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            detail,
            None,
        ),
        Err(_) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "shell execution task unavailable".into(),
            None,
        ),
    }
}

#[utoipa::path(get, path="/api/v1/shell/executions/{requestId}", responses((status=200, body=ShellExecution),(status=401, body=Problem),(status=404, body=Problem),(status=503, body=Problem)))]
async fn shell_get(State(st): State<ApiState>, Path(request_id): Path<String>) -> Response {
    let f = match factory(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match f.shell_execution(&request_id).await {
        Ok(Some(execution)) => shell_response(StatusCode::OK, &execution),
        Ok(None) => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            "shell execution not found".into(),
            None,
        ),
        Err(e) => map_err(e),
    }
}

async fn shell_sample(st: &ApiState, now: i64) -> serde_json::Value {
    let tools: Vec<serde_json::Value> = crate::executor::discover_tools()
        .into_iter()
        .map(|(name, path)| json!({"name":name,"available":path.is_some(),"path":path.map(|p|p.to_string_lossy().into_owned())}))
        .collect();
    let Some(f) = &st.factory else {
        return sample("unavailable", None, "executor", json!({"tools":tools}));
    };
    match f.shell_snapshot().await {
        Ok((total, running, succeeded, failed, latest)) => sample(
            "fresh",
            Some(now),
            "executor",
            json!({
                "total": total,
                "running": running, "succeeded": succeeded, "failed": failed,
                "inFlight": st.shell.running(),
                "latest": latest.map(|e| json!({
                    "requestId": e.request_id,
                    "projectId": e.project_id,
                    "status": e.status,
                    "exitCode": e.exit_code,
                    "durationMs": e.duration_ms,
                    "notifyStatus": e.notify_status,
                    "finishedAt": e.finished_at,
                })),
                "tools": tools,
            }),
        ),
        Err(_) => sample("unavailable", None, "executor", json!({"tools":tools})),
    }
}

#[cfg(test)]
mod clear_request_tests {
    use super::*;

    #[test]
    fn clear_request_is_strict() {
        assert!(serde_json::from_str::<ClearRequest>(r#"{"confirm":true}"#).is_ok());
        for bad in [
            r#"{"confirm":true,"target":"gpt"}"#,
            r#"{"confirm":"true"}"#,
            "{}",
            "null",
        ] {
            assert!(serde_json::from_str::<ClearRequest>(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod pm_settings_tests {
    use super::*;

    #[test]
    fn pm_mode_distinguishes_saved_effective_off_and_unknown() {
        let status = pm_status(Some(false), Some("1"), Some("1"), true);
        assert_eq!(status.effective_nudge_enabled, Some(true));
        assert_eq!(status.restart_required, Some(true));
        assert_eq!(pm_status(Some(false), Some("1"), Some("0"), true).restart_required, Some(false));
        for (runtime, nudge, observed) in [
            (Some("0"), Some("0"), true),
            (Some("1"), Some("invalid"), true),
            (Some("1"), Some("1"), false),
            (None, Some("1"), true),
        ] {
            let s = pm_status(Some(false), runtime, nudge, observed);
            assert_eq!(s.effective_nudge_enabled, None);
            assert_eq!(s.restart_required, None);
        }
        assert!(!pm_status(None, Some("1"), Some("1"), true).available);
        assert!(serde_json::from_str::<PmPatch>(r#"{"nudgeEnabled":true}"#).is_ok());
        for bad in [r#"{"nudgeEnabled":"true"}"#, r#"{"nudgeEnabled":true,"runtimeEnabled":true}"#, "{}", "null"] {
            assert!(serde_json::from_str::<PmPatch>(bad).is_err());
        }
    }
}
