CREATE TABLE shell_executions (
  request_id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  argv_json TEXT NOT NULL,
  timeout_secs INTEGER NOT NULL CHECK (timeout_secs >= 1),
  target TEXT NOT NULL CHECK (target IN ('gpt','muse')),
  status TEXT NOT NULL DEFAULT 'running'
    CHECK (status IN ('running','succeeded','failed','timed_out','spawn_failed','unknown')),
  exit_code INTEGER NULL,
  signal INTEGER NULL,
  stdout TEXT NOT NULL DEFAULT '',
  stderr TEXT NOT NULL DEFAULT '',
  stdout_truncated INTEGER NOT NULL DEFAULT 0,
  stderr_truncated INTEGER NOT NULL DEFAULT 0,
  duration_ms INTEGER NULL,
  notify_status TEXT NOT NULL DEFAULT 'pending'
    CHECK (notify_status IN ('pending','queued','unknown','unavailable')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  finished_at TEXT NULL
);
CREATE INDEX idx_shell_executions_status_created ON shell_executions(status, created_at);
