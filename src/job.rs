#![allow(unused)]

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{Mutex, broadcast},
};

#[derive(Clone, serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
enum JobRegisterKind {
    Auto,
    Manual,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct Job {
    id: i64,
    name: String,
    path: String,
    description: String,
    registered: JobRegisterKind,
    in_use: bool,
    created_at: String,
    updated_at: String,
}

impl Job {
    pub fn build_command(&self) -> std::io::Result<Command> {
        let dir = Path::new(&self.path);
        let r_script = dir.join("entry.R");
        let py_script = dir.join("entry.py");

        let mut cmd = match (r_script.is_file(), py_script.is_file()) {
            (true, false) => {
                let mut cmd = Command::new("Rscript");
                cmd.arg("--vanilla").arg(r_script);
                cmd
            }
            (false, true) => {
                let mut cmd = Command::new("python");
                cmd.arg(py_script);
                cmd
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Job must contain exactly one of entry.R or entry.py",
                ));
            }
        };

        cmd.current_dir(dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.as_std_mut().creation_flags(0x08000000);
        }

        Ok(cmd)
    }

    pub async fn run(
        &self,
        tx: broadcast::Sender<String>,
        log_path: PathBuf,
    ) -> std::io::Result<std::process::ExitStatus> {
        // logfile setup
        if let Some(parent) = log_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let log = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .await?;

        let log = Arc::new(Mutex::new(log));

        // child
        let mut child = self.build_command()?.spawn()?;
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

#[derive(serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
enum JobTriggerKind {
    Scheduled,
    Manual,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
enum JobStatusKind {
    Queued,
    Running,
    Success,
    Failed,
    Cancelled,
}

#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
struct JobRun {
    id: i64,
    job_id: i64,
    trigger: JobTriggerKind,
    status: JobStatusKind,
    log_path: Option<String>,
    started_at: Option<i64>,
    finished_at: Option<i64>,
    duration_ms: Option<i64>,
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

        let source_path = Path::new(path);
        if !source_path.is_absolute() {
            return Err(String::from("Job path must be an absolute path"));
        }

        let canonical_path = std::fs::canonicalize(source_path)
            .map_err(|_| String::from("Job dir does not exist"))?;
        if !canonical_path.is_dir() {
            return Err(String::from("Job path must be a directory"));
        }

        let has_r = canonical_path.join("entry.R").is_file();
        let has_python = canonical_path.join("entry.py").is_file();
        if has_r == has_python {
            return Err(String::from(
                "Job dir must contain exactly one of entry.R/.py",
            ));
        }
        Ok(true)
    }
}

pub async fn get_jobs(db: &sqlx::SqlitePool) -> sqlx::Result<Vec<Job>> {
    sqlx::query_as::<_, Job>(r#"SELECT * FROM jobs ORDER BY name"#)
        .fetch_all(db)
        .await
}

pub async fn put_job(
    db: &sqlx::SqlitePool,
    name: &str,
    path: &str,
    description: &str,
) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"
        INSERT INTO jobs (name, path, description, registered, in_use)
        VALUES (?1, ?2, ?3, 'manual', 1)
        RETURNING id 
        "#,
    )
    .bind(name)
    .bind(path)
    .bind(description)
    .fetch_one(db)
    .await
}
