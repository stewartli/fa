use std::{collections::HashSet, path::PathBuf, process::Stdio, sync::Arc};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{Mutex, broadcast},
};

#[derive(serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
enum JobRegisterKind {
    Auto,
    Manual,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct Job {
    id: i64,
    name: String,
    pub path: String,
    description: String,
    registered: JobRegisterKind,
    in_use: bool,
    created_at: String,
    updated_at: String,
}

impl Job {
    pub fn build_cmd(&self) -> std::io::Result<Command> {
        let dir = std::path::Path::new(&self.path);
        if crate::invalid_entry_file(dir) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Job dir must contain exactly one of entry.R or entry.py",
            ));
        }

        let file = if dir.join("entry.R").is_file() {
            dir.join("entry.R")
        } else {
            dir.join("entry.py")
        };

        let mut cmd = crate::get_cmd(&file);
        if file.extension().is_some_and(|x| x == "R") {
            cmd.arg("--vanilla").arg(&file);
        } else {
            cmd.arg(&file);
        }

        cmd.current_dir(dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        Ok(cmd)
    }

    pub async fn run(
        &self,
        run_id: i64,
        tx: broadcast::Sender<String>,
        log_path: PathBuf,
    ) -> std::io::Result<std::process::ExitStatus> {
        if let Some(x) = log_path.parent() {
            tokio::fs::create_dir_all(x).await?;
        }

        let log = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .await?;
        // stdout and stderr write to log file
        let log = Arc::new(Mutex::new(log));

        // child
        let mut child = self.build_cmd()?.spawn()?;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();

        let stdout_log = Arc::clone(&log);
        let stdout_tx = tx.clone();
        let stdout_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Some(x) = reader.next_line().await? {
                let msg = format!("[stdout] {x}");
                write_log(&stdout_log, &stdout_tx, &msg).await?;
            }
            Ok::<(), std::io::Error>(())
        });

        let stderr_log = Arc::clone(&log);
        let stderr_tx = tx;
        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Some(x) = reader.next_line().await? {
                let msg = format!("[stderr] {x}");
                write_log(&stderr_log, &stderr_tx, &msg).await?;
            }
            Ok::<(), std::io::Error>(())
        });

        let status = child.wait().await?;
        stdout_task.await.map_err(std::io::Error::other)??;
        stderr_task.await.map_err(std::io::Error::other)??;

        if status.success()
            && let Err(e) = render_report(std::path::Path::new(&self.path), run_id).await
        {
            eprintln!("Quarto failed: {e}");
        }

        Ok(status)
    }
}

async fn write_log(
    log: &Mutex<tokio::fs::File>,
    tx: &broadcast::Sender<String>,
    msg: &str,
) -> std::io::Result<()> {
    let mut file = log.lock().await;

    file.write_all(msg.as_bytes()).await?;
    file.write_all(b"\n").await?;
    file.flush().await?;

    let _ = tx.send(msg.to_string());
    Ok(())
}

async fn render_report(dir: &std::path::Path, run_id: i64) -> std::io::Result<()> {
    let report_name = "report.qmd";
    let report = dir.join(report_name);
    // /c/Users/stewartli/stproj/findata/r2r/report.qmd
    if !tokio::fs::try_exists(&report).await? {
        return Ok(());
    }

    // /c/Users/stewartli/stproj/findata/myfa/reports/1/index.html
    let output_dir = crate::reports_dir()?.join(run_id.to_string());
    tokio::fs::create_dir_all(&output_dir).await?;

    let mut cmd = crate::get_cmd(&report);
    cmd.arg("render")
        .arg(report_name)
        .arg("--output")
        .arg("index.html")
        .arg("--output-dir")
        .arg(&output_dir)
        .current_dir(dir)
        .kill_on_drop(true);

    let output = cmd.output().await?;
    if !output.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(())
}

#[derive(serde::Deserialize)]
pub struct NewJob {
    pub name: String,
    pub path: String,
    pub description: String,
}

impl NewJob {
    pub fn is_valid(&self) -> std::result::Result<bool, String> {
        let name = self.name.trim();
        let description = self.description.trim();
        let path = self.path.trim();
        if name.is_empty() || description.is_empty() || path.is_empty() {
            return Err(String::from("Name, path, and description are required"));
        }

        let source_path = std::path::Path::new(path);
        if !source_path.is_absolute() {
            return Err(String::from("Job path must be an absolute path"));
        }

        let canonical_path = std::fs::canonicalize(source_path)
            .map_err(|_| String::from("Job dir does not exist"))?;
        if !canonical_path.is_dir() {
            return Err(String::from("Job path must be a directory"));
        }

        if crate::invalid_entry_file(&canonical_path) {
            return Err(String::from(
                "Job dir must contain exactly one of entry.R or entry.py",
            ));
        }
        Ok(true)
    }
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum JobTriggerKind {
    Scheduled,
    Manual,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum JobStatusKind {
    Queued,
    Running,
    Success,
    Failed,
    Cancelled,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct JobRun {
    pub id: i64,
    pub job_id: i64,
    pub trigger: JobTriggerKind,
    pub status: JobStatusKind,
    pub log_path: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub duration_ms: Option<i64>,
}

#[derive(serde::Serialize, sqlx::FromRow)]
pub struct JobRunStats {
    total_jobs: i64,
    jobs_in_use: i64,
    runs_today: i64,
    success_rate: f64,
}

#[derive(serde::Serialize, sqlx::FromRow)]
pub struct JobRunRecent {
    id: i64,
    job_id: i64,
    name: String,
    trigger: JobTriggerKind,
    status: JobStatusKind,
    started_at: Option<i64>,
    duration_ms: Option<i64>,
}

#[derive(serde::Serialize)]
pub struct JobRunHistory {
    pub stats: JobRunStats,
    pub recent_runs: Vec<JobRunRecent>,
}

pub async fn discover_jobs(db: &sqlx::SqlitePool, jobs_dir: &std::path::Path) -> sqlx::Result<()> {
    if !jobs_dir.is_dir() {
        return Err(sqlx::Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} does not exist or is not a directory", crate::FA_ENV),
        )));
    }

    // possible job in env
    let mut discovered = vec![];
    let mut entries = tokio::fs::read_dir(jobs_dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        if !entry.file_type().await?.is_dir() {
            continue;
        }

        let path = tokio::fs::canonicalize(entry.path()).await?;
        if crate::invalid_entry_file(&path) {
            continue;
        }

        let Some(name) = path.file_name().and_then(|x| x.to_str()) else {
            continue;
        };

        let name = name.to_string();
        let description = name.clone();
        let path = path.to_string_lossy().into_owned();
        discovered.push((name, description, path));
    }

    // duplicated registered jobs
    let mut tx = db.begin().await?;
    let existing: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, name, path, registered FROM jobs")
            .fetch_all(&mut *tx)
            .await?;

    let existing_pairs: HashSet<(&str, &str)> = existing
        .iter()
        .map(|x| (x.1.as_str(), x.2.as_str()))
        .collect();

    let discovered_pairs: HashSet<(&str, &str)> = discovered
        .iter()
        .map(|(name, _, path)| (name.as_str(), path.as_str()))
        .collect();

    let mut db_names: HashSet<&str> = existing.iter().map(|x| x.1.as_str()).collect();
    let mut db_paths: HashSet<&str> = existing.iter().map(|x| x.2.as_str()).collect();

    // refresh in_use in db table
    for (id, name, path, registered) in &existing {
        if registered == "auto" {
            let in_use = discovered_pairs.contains(&(name, path));
            sqlx::query("UPDATE jobs SET in_use = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ? AND in_use != ?")
            .bind(in_use)
            .bind(id)
            .bind(in_use)
            .execute(&mut *tx)
            .await?;
        }
    }

    // register new jobs
    for (name, description, path) in &discovered {
        if existing_pairs.contains(&(name, path)) {
            continue;
        }
        if db_names.contains(name.as_str()) || db_paths.contains(path.as_str()) {
            println!("Job '{name}' is already registered or conflicts");
            continue;
        }
        sqlx::query("INSERT INTO jobs (name, description, path, registered, in_use) VALUES (?, ?, ?, 'auto', 1)")
        .bind(name)
        .bind(description)
        .bind(path)
        .execute(&mut *tx)
        .await?;

        db_names.insert(name);
        db_paths.insert(path);
    }

    tx.commit().await?;
    Ok(())
}

pub async fn get_jobs(db: &sqlx::SqlitePool) -> sqlx::Result<Vec<Job>> {
    sqlx::query_as(r#"SELECT * FROM jobs ORDER BY name"#)
        .fetch_all(db)
        .await
}

pub async fn get_job(db: &sqlx::SqlitePool, job_id: i64) -> sqlx::Result<Option<Job>> {
    sqlx::query_as("SELECT * FROM jobs WHERE id = ?")
        .bind(job_id)
        .fetch_optional(db)
        .await
}

pub async fn put_job(
    db: &sqlx::SqlitePool,
    name: &str,
    path: &str,
    description: &str,
) -> sqlx::Result<i64> {
    sqlx::query_scalar(r#"INSERT INTO jobs (name, path, description, registered, in_use) VALUES (?1, ?2, ?3, 'manual', 1) RETURNING id"#)
    .bind(name)
    .bind(path)
    .bind(description)
    .fetch_one(db)
    .await
}

pub async fn put_run(db: &sqlx::SqlitePool, job_id: i64) -> sqlx::Result<(i64, String)> {
    let run_id = sqlx::query_scalar(r#"INSERT INTO jobruns (job_id, "trigger", status) VALUES (?, 'manual', 'queued') RETURNING id"#)
    .bind(job_id)
    .fetch_one(db)
    .await?;

    let log_path = format!("logs/jobrun-{run_id:06}.log");
    sqlx::query("UPDATE jobruns SET log_path = ? WHERE id = ?")
        .bind(&log_path)
        .bind(run_id)
        .execute(db)
        .await?;

    Ok((run_id, log_path))
}

pub async fn start_run(db: &sqlx::SqlitePool, run_id: i64, started_at: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE jobruns SET status = 'running', started_at = ? WHERE id = ?")
        .bind(started_at)
        .bind(run_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn finish_run(
    db: &sqlx::SqlitePool,
    run_id: i64,
    status: &str,
    finished_at: i64,
    started_at: i64,
) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE jobruns SET status = ?, finished_at = ?, duration_ms = ? WHERE id = ?"#)
        .bind(status)
        .bind(finished_at)
        .bind(finished_at - started_at)
        .bind(run_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn status_run(db: &sqlx::SqlitePool, run_id: i64) -> sqlx::Result<Option<JobRun>> {
    sqlx::query_as("SELECT * FROM jobruns WHERE id = ?")
        .bind(run_id)
        .fetch_optional(db)
        .await
}

pub async fn log_run(db: &sqlx::SqlitePool, run_id: i64) -> sqlx::Result<Option<Option<String>>> {
    sqlx::query_scalar("SELECT log_path FROM jobruns WHERE id = ?")
        .bind(run_id)
        .fetch_optional(db)
        .await
}

pub async fn stats_run(db: &sqlx::SqlitePool) -> sqlx::Result<JobRunStats> {
    sqlx::query_as(
        r#"
        SELECT
            (SELECT COUNT(*) FROM jobs) AS total_jobs,
            (SELECT COUNT(*) FROM jobs WHERE in_use = 1) AS jobs_in_use,

            (SELECT COUNT(*) FROM jobruns
             WHERE started_at >=
                 strftime('%s', 'now', 'localtime', 'start of day') * 1000
            ) AS runs_today,

            COALESCE((
                SELECT ROUND( 100.0 * SUM(CASE WHEN status = 'success' THEN 1 ELSE 0 END) / NULLIF(COUNT(*), 0), 1)
                FROM jobruns
                WHERE started_at >= strftime('%s', 'now', 'localtime', 'start of day') * 1000 AND status IN ('success', 'failed')
            ), 0.0) AS success_rate
        "#,
    )
    .fetch_one(db)
    .await
}

pub async fn recent_run(db: &sqlx::SqlitePool) -> sqlx::Result<Vec<JobRunRecent>> {
    sqlx::query_as(
        r#"
        SELECT r.id, r.job_id, j.name, r."trigger" AS trigger, r.status, r.started_at, r.duration_ms
        FROM jobruns r
        JOIN jobs j ON j.id = r.job_id
        ORDER BY r.id DESC LIMIT 10
        "#,
    )
    .fetch_all(db)
    .await
}

pub async fn path_run(
    db: &sqlx::SqlitePool,
    run_id: i64,
) -> sqlx::Result<Option<(String, String)>> {
    sqlx::query_as(
        r#"
        SELECT j.path, r.status FROM jobruns r
        JOIN jobs j ON j.id = r.job_id WHERE r.id = ?
        "#,
    )
    .bind(run_id)
    .fetch_optional(db)
    .await
}
