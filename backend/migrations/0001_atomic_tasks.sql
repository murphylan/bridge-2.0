CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  root TEXT NOT NULL UNIQUE,
  repository TEXT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE tasks (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  title TEXT NOT NULL CHECK (length(trim(title)) > 0),
  description TEXT NOT NULL DEFAULT '',
  priority INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'Pending' CHECK (status IN ('Pending','InProgress','Completed','Cancelled')),
  assignee TEXT NULL,
  branch TEXT NULL,
  pr_number INTEGER NULL CHECK (pr_number IS NULL OR pr_number > 0),
  blocker TEXT NULL,
  milestone_id TEXT NULL,
  resolution_note TEXT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  completed_at TEXT NULL,
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
);
CREATE TABLE task_checks (
  task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
  id TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('DoR','DoD')),
  text TEXT NOT NULL CHECK (length(trim(text)) > 0),
  result TEXT NOT NULL DEFAULT 'Pending' CHECK (result IN ('Pending','Pass','Fail')),
  evidence TEXT NULL,
  PRIMARY KEY (task_id, id)
);
CREATE INDEX idx_tasks_project_status_priority ON tasks(project_id, status, priority, created_at, id);
CREATE INDEX idx_tasks_project_milestone ON tasks(project_id, milestone_id);
