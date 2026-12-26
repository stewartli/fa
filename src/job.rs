#![allow(unused)]

use std::path::Path;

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
    path: String,
    description: String,
    registered: JobRegisterKind,
    in_use: bool,
    created_at: String,
    updated_at: String,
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
