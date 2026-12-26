CREATE TABLE IF NOT EXISTS jobs(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  path TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL,
  registered TEXT NOT NULL DEFAULT 'auto' CHECK (registered IN ('auto', 'manual')),
  in_use INTEGER NOT NULL DEFAULT 1 CHECK (in_use IN (0, 1)),
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
)STRICT;

CREATE TABLE IF NOT EXISTS jobruns(
  id INTEGER PRIMARY KEY,
  job_id INTEGER NOT NULL,
  trigger TEXT NOT NULL CHECK (trigger IN ('manual', 'scheduled')),
  status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'success', 'failed', 'cancelled')),
  log_path TEXT,
  started_at INTEGER,
  finished_at INTEGER,
  duration_ms INTEGER,
  FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE RESTRICT
)STRICT;
