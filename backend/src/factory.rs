//! Unique project/task store: SQLite via SQLx (0214 frozen design).
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::HashSet;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}
impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::InProgress => "InProgress",
            Self::Completed => "Completed",
            Self::Cancelled => "Cancelled",
        }
    }
    fn parse(s: &str) -> Result<Self, FactoryError> {
        match s {
            "Pending" => Ok(Self::Pending),
            "InProgress" => Ok(Self::InProgress),
            "Completed" => Ok(Self::Completed),
            "Cancelled" => Ok(Self::Cancelled),
            _ => Err(FactoryError::Invalid(format!("status {s}"))),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum CheckKind {
    DoR,
    DoD,
}
impl CheckKind {
    fn as_str(&self) -> &'static str {
        match self {
            Self::DoR => "DoR",
            Self::DoD => "DoD",
        }
    }
    fn parse(s: &str) -> Result<Self, FactoryError> {
        match s {
            "DoR" => Ok(Self::DoR),
            "DoD" => Ok(Self::DoD),
            _ => Err(FactoryError::Invalid(format!("kind {s}"))),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum CheckResult {
    Pending,
    Pass,
    Fail,
}
impl CheckResult {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Pass => "Pass",
            Self::Fail => "Fail",
        }
    }
    fn parse(s: &str) -> Result<Self, FactoryError> {
        match s {
            "Pending" => Ok(Self::Pending),
            "Pass" => Ok(Self::Pass),
            "Fail" => Ok(Self::Fail),
            _ => Err(FactoryError::Invalid(format!("result {s}"))),
        }
    }
}

#[derive(Debug)]
pub enum FactoryError {
    Invalid(String),
    NotFound(String),
    Conflict {
        detail: String,
        current_revision: Option<i64>,
        conflicting_id: Option<String>,
    },
    Unavailable(String),
    Internal(String),
}
impl std::fmt::Display for FactoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(s) | Self::NotFound(s) | Self::Unavailable(s) | Self::Internal(s) => {
                write!(f, "{s}")
            }
            Self::Conflict { detail, .. } => write!(f, "{detail}"),
        }
    }
}
impl std::error::Error for FactoryError {}
fn db_err(e: sqlx::Error) -> FactoryError {
    let s = e.to_string();
    if s.contains("UNIQUE constraint") || s.contains("FOREIGN KEY constraint") {
        FactoryError::Conflict {
            detail: "constraint conflict".into(),
            current_revision: None,
            conflicting_id: None,
        }
    } else if s.contains("locked") || s.contains("busy") || s.contains("BUSY") {
        FactoryError::Unavailable("database busy".into())
    } else {
        FactoryError::Internal(s)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root: String,
    pub repository: Option<String>,
    pub created_at: String,
}
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectCreate {
    pub id: String,
    pub name: String,
    pub root: String,
    #[serde(default)]
    pub repository: Option<String>,
}
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectPatch {
    pub repository: Option<String>,
}
fn check_repository(v: &str) -> Result<(), FactoryError> {
    let mut parts = v.split('/');
    let (owner, repo) = match (parts.next(), parts.next(), parts.next()) {
        (Some(o), Some(r), None) => (o, r),
        _ => return Err(FactoryError::Invalid("repository must be owner/repo".into())),
    };
    let owner_ok = !owner.is_empty()
        && owner.len() <= 39
        && owner.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && !owner.ends_with('-')
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let repo_ok = !repo.is_empty()
        && repo.len() <= 100
        && repo != "."
        && repo != ".."
        && !repo.ends_with(".git")
        && repo.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if owner_ok && repo_ok {
        Ok(())
    } else {
        Err(FactoryError::Invalid("repository must be owner/repo".into()))
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskCheck {
    pub id: String,
    pub kind: CheckKind,
    pub text: String,
    pub result: CheckResult,
    pub evidence: Option<String>,
}
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckCreate {
    pub id: String,
    pub kind: CheckKind,
    pub text: String,
    #[serde(default)]
    pub result: Option<CheckResult>,
    #[serde(default)]
    pub evidence: Option<String>,
}
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub priority: i64,
    pub status: TaskStatus,
    pub assignee: Option<String>,
    pub branch: Option<String>,
    pub pr_number: Option<i64>,
    pub blocker: Option<String>,
    pub milestone_id: Option<String>,
    pub resolution_note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
    pub started_at: Option<String>,
    pub revision: i64,
}
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetail {
    #[serde(flatten)]
    pub task: Task,
    pub checks: Vec<TaskCheck>,
}
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskCreate {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub pr_number: Option<i64>,
    #[serde(default)]
    pub blocker: Option<String>,
    #[serde(default)]
    pub milestone_id: Option<String>,
    #[serde(default)]
    pub resolution_note: Option<String>,
    #[serde(default)]
    pub checks: Vec<CheckCreate>,
}
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default, deserialize_with = "double_option")]
    pub assignee: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub branch: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub pr_number: Option<Option<i64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub blocker: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub milestone_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub resolution_note: Option<Option<String>>,
}
impl TaskPatch {
    fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.priority.is_none()
            && self.status.is_none()
            && self.assignee.is_none()
            && self.branch.is_none()
            && self.pr_number.is_none()
            && self.blocker.is_none()
            && self.milestone_id.is_none()
            && self.resolution_note.is_none()
    }
}
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckPatch {
    pub op: String,
    pub id: String,
    #[serde(default)]
    pub kind: Option<CheckKind>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub result: Option<Option<CheckResult>>,
    #[serde(default, deserialize_with = "double_option")]
    pub evidence: Option<Option<String>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskQuery {
    pub project_id: String,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub milestone_id: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskPage {
    pub items: Vec<Task>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CheckMetrics {
    pub total: i64,
    pub pending: i64,
    pub pass: i64,
    pub fail: i64,
}
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskMetrics {
    pub project_id: String,
    pub milestone_id: Option<String>,
    pub total: i64,
    pub pending: i64,
    pub in_progress: i64,
    pub completed: i64,
    pub cancelled: i64,
    pub completion_rate: Option<f64>,
    pub dor: CheckMetrics,
    pub dod: CheckMetrics,
    pub dor_ready_tasks: i64,
    pub dor_not_ready_tasks: i64,
    pub dor_unspecified_tasks: i64,
    pub updated_at: String,
    pub completed_today_utc: i64,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}
fn check_id(id: &str) -> Result<(), FactoryError> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(FactoryError::Invalid(format!("invalid id {id}")))
    }
}
fn nonempty(v: &str, field: &str) -> Result<(), FactoryError> {
    if v.trim().is_empty() {
        Err(FactoryError::Invalid(format!("{field} empty")))
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShellExecution {
    pub request_id: String,
    pub project_id: String,
    pub argv: Vec<String>,
    pub timeout_secs: i64,
    pub target: String,
    pub status: String,
    pub exit_code: Option<i64>,
    pub signal: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub duration_ms: Option<i64>,
    pub notify_status: String,
    pub created_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
}

pub enum ShellClaim {
    Claimed(ShellExecution),
    Existing(ShellExecution),
    Conflict,
}

const SHELL_COLS: &str = "request_id,project_id,argv_json,timeout_secs,target,status,exit_code,signal,stdout,stderr,stdout_truncated,stderr_truncated,duration_ms,notify_status,created_at,updated_at,finished_at";
fn shell_from_row(r: &sqlx::sqlite::SqliteRow) -> Result<ShellExecution, FactoryError> {
    let argv_json: String = r.try_get("argv_json").map_err(db_err)?;
    Ok(ShellExecution {
        request_id: r.try_get("request_id").map_err(db_err)?,
        project_id: r.try_get("project_id").map_err(db_err)?,
        argv: serde_json::from_str(&argv_json)
            .map_err(|e| FactoryError::Internal(format!("argv_json: {e}")))?,
        timeout_secs: r.try_get("timeout_secs").map_err(db_err)?,
        target: r.try_get("target").map_err(db_err)?,
        status: r.try_get("status").map_err(db_err)?,
        exit_code: r.try_get("exit_code").map_err(db_err)?,
        signal: r.try_get("signal").map_err(db_err)?,
        stdout: r.try_get("stdout").map_err(db_err)?,
        stderr: r.try_get("stderr").map_err(db_err)?,
        stdout_truncated: r.try_get::<i64, _>("stdout_truncated").map_err(db_err)? != 0,
        stderr_truncated: r.try_get::<i64, _>("stderr_truncated").map_err(db_err)? != 0,
        duration_ms: r.try_get("duration_ms").map_err(db_err)?,
        notify_status: r.try_get("notify_status").map_err(db_err)?,
        created_at: r.try_get("created_at").map_err(db_err)?,
        updated_at: r.try_get("updated_at").map_err(db_err)?,
        finished_at: r.try_get("finished_at").map_err(db_err)?,
    })
}

/// Pure 3.11 eligibility: exactly one InProgress task, no
/// explicit blocker, assignee is a known agent.
pub fn task_nudge_assignee(items: &[Task], total: i64) -> Option<String> {
    if total != 1 || items.len() != 1 { return None; }
    let t = &items[0];
    if t.status != TaskStatus::InProgress { return None; }
    if t.blocker.as_deref().is_some_and(|b| !b.trim().is_empty()) {
        return None;
    }
    match t.assignee.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("gpt") => Some("gpt".into()),
        Some("muse") => Some("muse".into()),
        _ => None,
    }
}
#[derive(Clone)]
pub struct Factory {
    pool: SqlitePool,
}

const TASK_COLS:&str="id,project_id,title,description,priority,status,assignee,branch,pr_number,blocker,milestone_id,resolution_note,created_at,updated_at,completed_at,started_at,revision";
fn task_from_row(r: &sqlx::sqlite::SqliteRow) -> Result<Task, FactoryError> {
    Ok(Task {
        id: r.try_get("id").map_err(db_err)?,
        project_id: r.try_get("project_id").map_err(db_err)?,
        title: r.try_get("title").map_err(db_err)?,
        description: r.try_get("description").map_err(db_err)?,
        priority: r.try_get("priority").map_err(db_err)?,
        status: TaskStatus::parse(&r.try_get::<String, _>("status").map_err(db_err)?)?,
        assignee: r.try_get("assignee").map_err(db_err)?,
        branch: r.try_get("branch").map_err(db_err)?,
        pr_number: r.try_get("pr_number").map_err(db_err)?,
        blocker: r.try_get("blocker").map_err(db_err)?,
        milestone_id: r.try_get("milestone_id").map_err(db_err)?,
        resolution_note: r.try_get("resolution_note").map_err(db_err)?,
        created_at: r.try_get("created_at").map_err(db_err)?,
        updated_at: r.try_get("updated_at").map_err(db_err)?,
        completed_at: r.try_get("completed_at").map_err(db_err)?,
        started_at: r.try_get("started_at").unwrap_or(None),
        revision: r.try_get("revision").map_err(db_err)?,
    })
}
async fn now_tx(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> Result<String, FactoryError> {
    sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}
async fn detail_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<TaskDetail, FactoryError> {
    let row = sqlx::query(&format!("SELECT {TASK_COLS} FROM tasks WHERE id=?"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(|| FactoryError::NotFound(format!("task {id}")))?;
    let task = task_from_row(&row)?;
    let rows = sqlx::query(
        "SELECT id,kind,text,result,evidence FROM task_checks WHERE task_id=? ORDER BY kind,id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut checks = Vec::new();
    for r in &rows {
        checks.push(TaskCheck {
            id: r.try_get("id").map_err(db_err)?,
            kind: CheckKind::parse(&r.try_get::<String, _>("kind").map_err(db_err)?)?,
            text: r.try_get("text").map_err(db_err)?,
            result: CheckResult::parse(&r.try_get::<String, _>("result").map_err(db_err)?)?,
            evidence: r.try_get("evidence").map_err(db_err)?,
        });
    }
    Ok(TaskDetail { task, checks })
}

impl Factory {
    pub async fn open(data_dir: &Path) -> Result<Self, FactoryError> {
        if !data_dir.is_absolute() {
            return Err(FactoryError::Invalid("data_dir must be absolute".into()));
        }
        std::fs::create_dir_all(data_dir).map_err(|e| {
            FactoryError::Unavailable(format!("data_dir {}: {e}", data_dir.display()))
        })?;
        let path = data_dir.join("bridge.sqlite3");
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))
            .map_err(|e| FactoryError::Unavailable(e.to_string()))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_millis(2000));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(|e| FactoryError::Unavailable(format!("{}: {e}", path.display())))?;
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| FactoryError::Unavailable(format!("migrate {}: {e}", path.display())))?;
        Ok(Self { pool })
    }
    pub async fn reset_history(&self) -> Result<(u64,u64), FactoryError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let before: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM tasks WHERE status!='Completed'), (SELECT COALESCE(SUM(revision),0) FROM tasks WHERE status!='Completed'), (SELECT COUNT(*) FROM task_checks c JOIN tasks t ON t.id=c.task_id WHERE t.status!='Completed')").fetch_one(&mut *tx).await.map_err(db_err)?;
        sqlx::query("DELETE FROM task_checks WHERE task_id IN (SELECT id FROM tasks WHERE status='Completed')").execute(&mut *tx).await.map_err(db_err)?;
        let tasks = sqlx::query("DELETE FROM tasks WHERE status='Completed'").execute(&mut *tx).await.map_err(db_err)?.rows_affected();
        let shell = sqlx::query("DELETE FROM shell_executions WHERE status IN ('succeeded','failed','timed_out','spawn_failed') AND notify_status='unavailable'").execute(&mut *tx).await.map_err(db_err)?.rows_affected();
        let after: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM tasks WHERE status!='Completed'), (SELECT COALESCE(SUM(revision),0) FROM tasks WHERE status!='Completed'), (SELECT COUNT(*) FROM task_checks c JOIN tasks t ON t.id=c.task_id WHERE t.status!='Completed')").fetch_one(&mut *tx).await.map_err(db_err)?;
        if before != after { return Err(FactoryError::Invalid("unfinished tasks changed".into())); }
        tx.commit().await.map_err(db_err)?;
        Ok((tasks, shell))
    }
    pub async fn close(&self) {
        self.pool.close().await;
    }
    pub async fn add_project(&self, input: ProjectCreate) -> Result<Project, FactoryError> {
        check_id(&input.id)?;
        nonempty(&input.name, "name")?;
        let root = Path::new(&input.root);
        if !root.is_absolute() {
            return Err(FactoryError::Invalid("root must be absolute".into()));
        }
        let canon = root
            .canonicalize()
            .map_err(|e| FactoryError::Invalid(format!("root {}: {e}", input.root)))?;
        if !canon.is_dir() {
            return Err(FactoryError::Invalid("root not a directory".into()));
        }
        let root_s = canon.to_string_lossy().into_owned();
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let now = now_tx(&mut tx).await?;
        let r = sqlx::query(
            "INSERT INTO projects(id,name,root,repository,created_at) VALUES(?,?,?,?,?)",
        )
        .bind(&input.id)
        .bind(&input.name)
        .bind(&root_s)
        .bind(&input.repository)
        .bind(&now)
        .execute(&mut *tx)
        .await;
        if let Err(e) = r {
            let s = e.to_string();
            if s.contains("UNIQUE") {
                return Err(FactoryError::Conflict {
                    detail: format!("project id or root conflict: {}", input.id),
                    current_revision: None,
                    conflicting_id: Some(input.id.clone()),
                });
            }
            return Err(db_err(e));
        }
        tx.commit().await.map_err(db_err)?;
        self.project(&input.id).await
    }
    pub async fn patch_project_repository(
        &self,
        id: &str,
        repository: Option<String>,
    ) -> Result<Project, FactoryError> {
        check_id(id)?;
        let repository = repository
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| FactoryError::Invalid("repository empty".into()))?;
        check_repository(&repository)?;
        let r = sqlx::query(
            "UPDATE projects SET repository=? WHERE id=? AND (repository IS NULL OR repository=?)",
        )
        .bind(&repository)
        .bind(id)
        .bind(&repository)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        if r.rows_affected() == 0 {
            let current = self.project(id).await?;
            return Err(FactoryError::Conflict {
                detail: format!("project {id} repository already set: {:?}", current.repository),
                current_revision: None,
                conflicting_id: Some(id.into()),
            });
        }
        self.project(id).await
    }
    pub async fn project(&self, id: &str) -> Result<Project, FactoryError> {
        let r = sqlx::query("SELECT id,name,root,repository,created_at FROM projects WHERE id=?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?
            .ok_or_else(|| FactoryError::NotFound(format!("project {id}")))?;
        Ok(Project {
            id: r.try_get("id").map_err(db_err)?,
            name: r.try_get("name").map_err(db_err)?,
            root: r.try_get("root").map_err(db_err)?,
            repository: r.try_get("repository").map_err(db_err)?,
            created_at: r.try_get("created_at").map_err(db_err)?,
        })
    }
    pub async fn projects(&self) -> Result<Vec<Project>, FactoryError> {
        let rows =
            sqlx::query("SELECT id,name,root,repository,created_at FROM projects ORDER BY id")
                .fetch_all(&self.pool)
                .await
                .map_err(db_err)?;
        rows.iter()
            .map(|r| {
                Ok(Project {
                    id: r.try_get("id").map_err(db_err)?,
                    name: r.try_get("name").map_err(db_err)?,
                    root: r.try_get("root").map_err(db_err)?,
                    repository: r.try_get("repository").map_err(db_err)?,
                    created_at: r.try_get("created_at").map_err(db_err)?,
                })
            })
            .collect()
    }
    /// 3.11: assignee of the unique current InProgress task.
    /// Ambiguous (not exactly one project / not exactly one
    /// InProgress), explicitly blocked, or unknown assignee
    /// means no task-nudge eligibility (fail closed).
    pub async fn current_task_assignee(&self) -> Option<String> {
        let projects = self.projects().await.ok()?;
        if projects.len() != 1 { return None; }
        let page = self.list(TaskQuery {
            project_id: projects[0].id.clone(),
            status: Some(TaskStatus::InProgress),
            milestone_id: None, limit: Some(2), offset: Some(0),
        }).await.ok()?;
        task_nudge_assignee(&page.items, page.total)
    }
    pub async fn project_count(&self) -> Result<u64, FactoryError> {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
            .fetch_one(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(n as u64)
    }
    pub async fn create(
        &self,
        project_id: &str,
        items: Vec<TaskCreate>,
    ) -> Result<Vec<TaskDetail>, FactoryError> {
        if items.is_empty() || items.len() > 200 {
            return Err(FactoryError::Invalid("tasks must be 1..=200".into()));
        }
        let mut seen = HashSet::new();
        for t in &items {
            check_id(&t.id)?;
            nonempty(&t.title, "title")?;
            if !seen.insert(t.id.clone()) {
                return Err(FactoryError::Conflict {
                    detail: format!("duplicate id in batch {}", t.id),
                    current_revision: None,
                    conflicting_id: Some(t.id.clone()),
                });
            }
            if let Some(p) = t.pr_number {
                if p <= 0 {
                    return Err(FactoryError::Invalid("prNumber must be positive".into()));
                }
            }
            let mut cseen = HashSet::new();
            for c in &t.checks {
                check_id(&c.id)?;
                nonempty(&c.text, "check text")?;
                if !cseen.insert(c.id.clone()) {
                    return Err(FactoryError::Invalid(format!(
                        "duplicate check id {}",
                        c.id
                    )));
                }
            }
        }
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE id=?")
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        if exists == 0 {
            return Err(FactoryError::NotFound(format!("project {project_id}")));
        }
        let now = now_tx(&mut tx).await?;
        for t in &items {
            let status = t.status.clone().unwrap_or(TaskStatus::Pending);
            let completed = if status == TaskStatus::Completed {
                Some(now.clone())
            } else {
                None
            };
            let r=sqlx::query("INSERT INTO tasks(id,project_id,title,description,priority,status,assignee,branch,pr_number,blocker,milestone_id,resolution_note,created_at,updated_at,completed_at,revision) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,1)")
                .bind(&t.id).bind(project_id).bind(&t.title).bind(t.description.clone().unwrap_or_default())
                .bind(t.priority.unwrap_or(0)).bind(status.as_str()).bind(&t.assignee).bind(&t.branch)
                .bind(t.pr_number).bind(&t.blocker).bind(&t.milestone_id).bind(&t.resolution_note)
                .bind(&now).bind(&now).bind(&completed).execute(&mut *tx).await;
            if let Err(e) = r {
                let s = e.to_string();
                if s.contains("UNIQUE") {
                    return Err(FactoryError::Conflict {
                        detail: format!("task id conflict {}", t.id),
                        current_revision: None,
                        conflicting_id: Some(t.id.clone()),
                    });
                }
                return Err(db_err(e));
            }
            for c in &t.checks {
                sqlx::query("INSERT INTO task_checks(task_id,id,kind,text,result,evidence) VALUES(?,?,?,?,?,?)")
                    .bind(&t.id).bind(&c.id).bind(c.kind.as_str()).bind(&c.text)
                    .bind(c.result.clone().unwrap_or(CheckResult::Pending).as_str()).bind(&c.evidence)
                    .execute(&mut *tx).await.map_err(db_err)?;
            }
        }
        let mut out = Vec::new();
        for t in &items {
            out.push(detail_tx(&mut tx, &t.id).await?);
        }
        tx.commit().await.map_err(db_err)?;
        Ok(out)
    }
    pub async fn get(&self, id: &str) -> Result<TaskDetail, FactoryError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let d = detail_tx(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(d)
    }
    pub async fn list(&self, q: TaskQuery) -> Result<TaskPage, FactoryError> {
        let limit = q.limit.unwrap_or(50);
        let offset = q.offset.unwrap_or(0);
        if !(1..=200).contains(&limit) || offset < 0 {
            return Err(FactoryError::Invalid("limit 1..=200, offset >=0".into()));
        }
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE id=?")
            .bind(&q.project_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        if exists == 0 {
            return Err(FactoryError::NotFound(format!("project {}", q.project_id)));
        }
        let status_s = q.status.as_ref().map(|s| s.as_str());
        let total:i64=sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE project_id=? AND (? IS NULL OR status=?) AND (? IS NULL OR milestone_id=?)")
            .bind(&q.project_id).bind(status_s).bind(status_s).bind(&q.milestone_id).bind(&q.milestone_id)
            .fetch_one(&mut *tx).await.map_err(db_err)?;
        let rows=sqlx::query(&format!("SELECT {TASK_COLS} FROM tasks WHERE project_id=? AND (? IS NULL OR status=?) AND (? IS NULL OR milestone_id=?) ORDER BY priority DESC, created_at ASC, id ASC LIMIT ? OFFSET ?"))
            .bind(&q.project_id).bind(status_s).bind(status_s).bind(&q.milestone_id).bind(&q.milestone_id).bind(limit).bind(offset)
            .fetch_all(&mut *tx).await.map_err(db_err)?;
        let items = rows
            .iter()
            .map(task_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        tx.commit().await.map_err(db_err)?;
        Ok(TaskPage {
            items,
            total,
            limit,
            offset,
        })
    }
    pub async fn update(
        &self,
        id: &str,
        expected: i64,
        patch: TaskPatch,
    ) -> Result<TaskDetail, FactoryError> {
        if patch.is_empty() {
            return Err(FactoryError::Invalid("empty patch".into()));
        }
        if let Some(t) = &patch.title {
            nonempty(t, "title")?;
        }
        if let Some(Some(p)) = patch.pr_number {
            if p <= 0 {
                return Err(FactoryError::Invalid("prNumber must be positive".into()));
            }
        }
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let old = detail_tx(&mut tx, id).await?.task;
        if old.revision != expected {
            return Err(FactoryError::Conflict {
                detail: format!("revision conflict for {id}"),
                current_revision: Some(old.revision),
                conflicting_id: Some(id.into()),
            });
        }
        let now = now_tx(&mut tx).await?;
        let status = patch.status.clone().unwrap_or_else(|| old.status.clone());
        let completed = if status == TaskStatus::Completed {
            if old.status == TaskStatus::Completed {
                old.completed_at.clone()
            } else {
                Some(now.clone())
            }
        } else {
            None
        };
        let started = if status == TaskStatus::InProgress && old.status != TaskStatus::InProgress {
            Some(now.clone())
        } else { old.started_at.clone() };
        let pick = |v: &Option<Option<String>>, o: &Option<String>| match v {
            Some(x) => x.clone(),
            None => o.clone(),
        };
        let res=sqlx::query("UPDATE tasks SET title=?,description=?,priority=?,status=?,assignee=?,branch=?,pr_number=?,blocker=?,milestone_id=?,resolution_note=?,updated_at=?,completed_at=?,started_at=?,revision=revision+1 WHERE id=? AND revision=?")
            .bind(patch.title.clone().unwrap_or_else(||old.title.clone()))
            .bind(patch.description.clone().unwrap_or_else(||old.description.clone()))
            .bind(patch.priority.unwrap_or(old.priority)).bind(status.as_str())
            .bind(pick(&patch.assignee,&old.assignee)).bind(pick(&patch.branch,&old.branch))
            .bind(match patch.pr_number{Some(x)=>x,None=>old.pr_number})
            .bind(pick(&patch.blocker,&old.blocker)).bind(pick(&patch.milestone_id,&old.milestone_id))
            .bind(pick(&patch.resolution_note,&old.resolution_note))
            .bind(&now).bind(&completed).bind(&started).bind(id).bind(expected)
            .execute(&mut *tx).await.map_err(db_err)?;
        if res.rows_affected() == 0 {
            return Err(FactoryError::Conflict {
                detail: format!("revision conflict for {id}"),
                current_revision: Some(old.revision),
                conflicting_id: Some(id.into()),
            });
        }
        let d = detail_tx(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(d)
    }
    pub async fn update_check(
        &self,
        id: &str,
        expected: i64,
        changes: Vec<CheckPatch>,
    ) -> Result<TaskDetail, FactoryError> {
        if changes.is_empty() {
            return Err(FactoryError::Invalid("empty changes".into()));
        }
        let mut seen = HashSet::new();
        for c in &changes {
            check_id(&c.id)?;
            if !seen.insert(c.id.clone()) {
                return Err(FactoryError::Invalid(format!("duplicate change {}", c.id)));
            }
            if c.op != "upsert" && c.op != "remove" {
                return Err(FactoryError::Invalid(format!("op {}", c.op)));
            }
        }
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let old = detail_tx(&mut tx, id).await?;
        if old.task.revision != expected {
            return Err(FactoryError::Conflict {
                detail: format!("revision conflict for {id}"),
                current_revision: Some(old.task.revision),
                conflicting_id: Some(id.into()),
            });
        }
        let now = now_tx(&mut tx).await?;
        let res = sqlx::query(
            "UPDATE tasks SET updated_at=?,revision=revision+1 WHERE id=? AND revision=?",
        )
        .bind(&now)
        .bind(id)
        .bind(expected)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if res.rows_affected() == 0 {
            return Err(FactoryError::Conflict {
                detail: "revision conflict".into(),
                current_revision: Some(old.task.revision),
                conflicting_id: Some(id.into()),
            });
        }
        for c in &changes {
            let existing = old.checks.iter().find(|x| x.id == c.id);
            if c.op == "remove" {
                if existing.is_none() {
                    return Err(FactoryError::NotFound(format!("check {}", c.id)));
                }
                sqlx::query("DELETE FROM task_checks WHERE task_id=? AND id=?")
                    .bind(id)
                    .bind(&c.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
            } else if let Some(ex) = existing {
                let def_changed = (c.kind.is_some() && c.kind.as_ref() != Some(&ex.kind))
                    || (c.text.is_some() && c.text.as_deref() != Some(ex.text.as_str()));
                if let Some(t) = &c.text {
                    nonempty(t, "check text")?;
                }
                let kind = c.kind.clone().unwrap_or_else(|| ex.kind.clone());
                let text = c.text.clone().unwrap_or_else(|| ex.text.clone());
                let (result, evidence) = if def_changed {
                    (CheckResult::Pending, None)
                } else {
                    (
                        match &c.result {
                            Some(Some(r)) => r.clone(),
                            Some(None) => CheckResult::Pending,
                            None => ex.result.clone(),
                        },
                        match &c.evidence {
                            Some(x) => x.clone(),
                            None => ex.evidence.clone(),
                        },
                    )
                };
                sqlx::query("UPDATE task_checks SET kind=?,text=?,result=?,evidence=? WHERE task_id=? AND id=?")
                    .bind(kind.as_str()).bind(&text).bind(result.as_str()).bind(&evidence).bind(id).bind(&c.id)
                    .execute(&mut *tx).await.map_err(db_err)?;
            } else {
                let kind = c
                    .kind
                    .clone()
                    .ok_or_else(|| FactoryError::Invalid("new check requires kind".into()))?;
                let text = c
                    .text
                    .clone()
                    .ok_or_else(|| FactoryError::Invalid("new check requires text".into()))?;
                nonempty(&text, "check text")?;
                let result = match &c.result {
                    Some(Some(r)) => r.clone(),
                    _ => CheckResult::Pending,
                };
                let evidence = match &c.evidence {
                    Some(x) => x.clone(),
                    None => None,
                };
                sqlx::query("INSERT INTO task_checks(task_id,id,kind,text,result,evidence) VALUES(?,?,?,?,?,?)")
                    .bind(id).bind(&c.id).bind(kind.as_str()).bind(&text).bind(result.as_str()).bind(&evidence)
                    .execute(&mut *tx).await.map_err(db_err)?;
            }
        }
        let d = detail_tx(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(d)
    }
    pub async fn metrics(
        &self,
        project_id: &str,
        milestone_id: Option<&str>,
    ) -> Result<TaskMetrics, FactoryError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE id=?")
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        if exists == 0 {
            return Err(FactoryError::NotFound(format!("project {project_id}")));
        }
        let mut by_status = std::collections::HashMap::new();
        for st in ["Pending", "InProgress", "Completed", "Cancelled"] {
            let n:i64=sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE project_id=? AND status=? AND (? IS NULL OR milestone_id=?)")
                .bind(project_id).bind(st).bind(milestone_id).bind(milestone_id).fetch_one(&mut *tx).await.map_err(db_err)?;
            by_status.insert(st, n);
        }
        let total: i64 = by_status.values().sum();
        let completed = by_status["Completed"];
        let cancelled = by_status["Cancelled"];
        let denom = total - cancelled;
        let completion_rate = if denom == 0 {
            None
        } else {
            Some(completed as f64 / denom as f64)
        };
        let mut cms = Vec::new();
        for kind in ["DoR", "DoD"] {
            let mut cm = CheckMetrics::default();
            for (res, field) in [("Pending", 0), ("Pass", 1), ("Fail", 2)] {
                let n:i64=sqlx::query_scalar("SELECT COUNT(*) FROM task_checks c JOIN tasks t ON t.id=c.task_id WHERE t.project_id=? AND t.status<>'Cancelled' AND c.kind=? AND c.result=? AND (? IS NULL OR t.milestone_id=?)")
                    .bind(project_id).bind(kind).bind(res).bind(milestone_id).bind(milestone_id).fetch_one(&mut *tx).await.map_err(db_err)?;
                match field {
                    0 => cm.pending = n,
                    1 => cm.pass = n,
                    _ => cm.fail = n,
                }
            }
            cm.total = cm.pending + cm.pass + cm.fail;
            cms.push(cm);
        }
        let dor_ready:i64=sqlx::query_scalar("SELECT COUNT(*) FROM tasks t WHERE t.project_id=? AND t.status<>'Cancelled' AND (? IS NULL OR t.milestone_id=?) AND EXISTS(SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR') AND NOT EXISTS(SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR' AND c.result<>'Pass')")
            .bind(project_id).bind(milestone_id).bind(milestone_id).fetch_one(&mut *tx).await.map_err(db_err)?;
        let dor_not:i64=sqlx::query_scalar("SELECT COUNT(*) FROM tasks t WHERE t.project_id=? AND t.status<>'Cancelled' AND (? IS NULL OR t.milestone_id=?) AND EXISTS(SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR' AND c.result<>'Pass')")
            .bind(project_id).bind(milestone_id).bind(milestone_id).fetch_one(&mut *tx).await.map_err(db_err)?;
        let dor_un:i64=sqlx::query_scalar("SELECT COUNT(*) FROM tasks t WHERE t.project_id=? AND t.status<>'Cancelled' AND (? IS NULL OR t.milestone_id=?) AND NOT EXISTS(SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR')")
            .bind(project_id).bind(milestone_id).bind(milestone_id).fetch_one(&mut *tx).await.map_err(db_err)?;
        let completed_today_utc: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM tasks WHERE project_id=? AND status='Completed' AND completed_at>=date('now') AND (? IS NULL OR milestone_id=?)",
        )
        .bind(project_id)
        .bind(milestone_id)
        .bind(milestone_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        let updated_at = now_tx(&mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(TaskMetrics {
            project_id: project_id.into(),
            milestone_id: milestone_id.map(|s| s.into()),
            total,
            pending: by_status["Pending"],
            in_progress: by_status["InProgress"],
            completed,
            cancelled,
            completion_rate,
            dor: cms[0].clone(),
            dod: cms[1].clone(),
            dor_ready_tasks: dor_ready,
            dor_not_ready_tasks: dor_not,
            dor_unspecified_tasks: dor_un,
            updated_at,
            completed_today_utc,
        })
    }
    pub async fn recommended_pending(
        &self,
        project_id: &str,
    ) -> Result<Option<String>, FactoryError> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT t.id FROM tasks t WHERE t.project_id=? AND t.status='Pending' AND EXISTS (SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR') AND NOT EXISTS (SELECT 1 FROM task_checks c WHERE c.task_id=t.id AND c.kind='DoR' AND c.result<>'Pass') ORDER BY t.priority DESC, t.created_at ASC, t.id ASC LIMIT 1")
            .bind(project_id).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(id)
    }
    /// Atomically claim a shell execution by requestId. Same ID +
    /// same identity returns the existing record (never re-runs);
    /// same ID + different identity is a conflict. Storage failure
    /// fails closed before any spawn.
    pub async fn claim_shell_execution(
        &self,
        request_id: &str,
        project_id: &str,
        argv: &[String],
        timeout_secs: i64,
        target: &str,
    ) -> Result<ShellClaim, FactoryError> {
        let argv_json = serde_json::to_string(argv)
            .map_err(|e| FactoryError::Internal(e.to_string()))?;
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let now = now_tx(&mut tx).await?;
        let inserted = sqlx::query(
            "INSERT INTO shell_executions(request_id,project_id,argv_json,timeout_secs,target,status,created_at,updated_at) VALUES(?,?,?,?,?,'running',?,?) ON CONFLICT(request_id) DO NOTHING",
        )
        .bind(request_id)
        .bind(project_id)
        .bind(&argv_json)
        .bind(timeout_secs)
        .bind(target)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        let row = sqlx::query(&format!(
            "SELECT {SHELL_COLS} FROM shell_executions WHERE request_id=?"
        ))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let existing = shell_from_row(&row)?;
        if inserted.rows_affected() == 1 {
            return Ok(ShellClaim::Claimed(existing));
        }
        if existing.project_id == project_id
            && existing.argv == argv
            && existing.timeout_secs == timeout_secs
            && existing.target == target
        {
            Ok(ShellClaim::Existing(existing))
        } else {
            Ok(ShellClaim::Conflict)
        }
    }
    pub async fn shell_execution(
        &self,
        request_id: &str,
    ) -> Result<Option<ShellExecution>, FactoryError> {
        let row = sqlx::query(&format!(
            "SELECT {SHELL_COLS} FROM shell_executions WHERE request_id=?"
        ))
        .bind(request_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_err)?;
        row.as_ref().map(shell_from_row).transpose()
    }
    /// Persist the terminal result. Only a running row transitions;
    /// a write failure is reported, never disguised as success.
    pub async fn finish_shell_execution(
        &self,
        request_id: &str,
        result: &crate::executor::ExecResult,
    ) -> Result<(), FactoryError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        let now = now_tx(&mut tx).await?;
        let r = sqlx::query(
            "UPDATE shell_executions SET status=?,exit_code=?,signal=?,stdout=?,stderr=?,stdout_truncated=?,stderr_truncated=?,duration_ms=?,updated_at=?,finished_at=? WHERE request_id=? AND status='running'",
        )
        .bind(&result.status)
        .bind(result.exit_code.map(|v| v as i64))
        .bind(result.signal.map(|v| v as i64))
        .bind(&result.stdout)
        .bind(&result.stderr)
        .bind(result.stdout_truncated as i64)
        .bind(result.stderr_truncated as i64)
        .bind(result.duration_ms as i64)
        .bind(&now)
        .bind(&now)
        .bind(request_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if r.rows_affected() != 1 {
            return Err(FactoryError::Conflict {
                detail: format!("shell execution not running: {request_id}"),
                current_revision: None,
                conflicting_id: Some(request_id.into()),
            });
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }
    pub async fn set_shell_notify(
        &self,
        request_id: &str,
        notify_status: &str,
    ) -> Result<(), FactoryError> {
        sqlx::query(
            "UPDATE shell_executions SET notify_status=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE request_id=?",
        )
        .bind(notify_status)
        .bind(request_id)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }
    /// Restart recovery: executions left running by a previous
    /// process become unknown and are never re-run automatically.
    /// Terminal rows whose receipt was still pending may or may
    /// not have been published: notify becomes unknown, never
    /// resent. Returns running rows recovered.
    pub async fn recover_shell_executions(&self) -> Result<u64, FactoryError> {
        let r = sqlx::query(
            "UPDATE shell_executions SET status='unknown',notify_status='unavailable',updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),finished_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE status='running'",
        )
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "UPDATE shell_executions SET notify_status='unknown',updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE status<>'running' AND notify_status='pending'",
        )
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(r.rows_affected())
    }
    /// Persist an unknown terminal state when the real result
    /// could not be stored; never re-runs the command.
    pub async fn mark_shell_unknown(
        &self,
        request_id: &str,
        reason: &str,
    ) -> Result<(), FactoryError> {
        sqlx::query(
            "UPDATE shell_executions SET status='unknown',stderr=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),finished_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE request_id=? AND status='running'",
        )
        .bind(reason)
        .bind(request_id)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }
    /// (total, running, latest) for the factory snapshot.
    pub async fn shell_snapshot(
        &self,
    ) -> Result<(i64, i64, i64, i64, Option<ShellExecution>), FactoryError> {
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shell_executions")
            .fetch_one(&self.pool)
            .await
            .map_err(db_err)?;
        let running: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM shell_executions WHERE status='running'",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(db_err)?;
        let row = sqlx::query(&format!(
            "SELECT {SHELL_COLS} FROM shell_executions ORDER BY created_at DESC, request_id DESC LIMIT 1"
        ))
        .fetch_optional(&self.pool)
        .await
        .map_err(db_err)?;
        let latest = row.as_ref().map(shell_from_row).transpose()?;
        let succeeded: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shell_executions WHERE status='succeeded'").fetch_one(&self.pool).await.map_err(db_err)?;
        let failed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shell_executions WHERE status IN ('failed','timed_out','spawn_failed')").fetch_one(&self.pool).await.map_err(db_err)?;
        Ok((total, running, succeeded, failed, latest))
    }
}
