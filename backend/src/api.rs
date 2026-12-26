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
}

#[derive(OpenApi)]
#[openapi(
    paths(
        create_project,
        list_projects,
        create_tasks,
        list_tasks,
        get_task,
        patch_task,
        patch_checks,
        task_metrics
    ),
    components(schemas(
        Problem,
        Project,
        ProjectCreate,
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
        ItemsTaskDetail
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
        FactoryError::Unavailable(s) => {
            problem(StatusCode::SERVICE_UNAVAILABLE, "unavailable", s, None)
        }
        FactoryError::Internal(s) => {
            problem(StatusCode::INTERNAL_SERVER_ERROR, "internal", s, None)
        }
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
    let Some(token) = &st.token else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "task API token not configured".into(),
            None,
        );
    };
    if token.is_empty() {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "task API token not configured".into(),
            None,
        );
    }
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

pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/projects", post(create_project).get(list_projects))
        .route("/api/v1/tasks", post(create_tasks).get(list_tasks))
        .route("/api/v1/tasks/{id}", get(get_task).patch(patch_task))
        .route("/api/v1/tasks/{id}/checks", patch(patch_checks))
        .route("/api/v1/projects/{id}/task-metrics", get(task_metrics))
        .route("/api/v1/openapi.json", get(openapi))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state)
}
