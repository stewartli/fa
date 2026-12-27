use std::{
    collections::HashMap,
    convert::Infallible,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{FromRef, Path, State},
    http::StatusCode,
    response::{
        IntoResponse, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::stream;
use tokio::sync::{Mutex, broadcast};
use tower_http::services::{ServeDir, ServeFile};

use crate::{db, job};

pub async fn start_server() -> std::io::Result<()> {
    let db = db::init_db().await.map_err(std::io::Error::other)?;
    let app_state = AppState {
        db,
        runs: Arc::new(Mutex::new(HashMap::new())),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;

    let app = Router::new()
        .route("/health", get(async || "running ok"))
        .route("/api/v1/job", get(list_jobs).post(register_job))
        .route("/api/v1/job/{id}/run", post(run_job))
        .route("/api/v1/runs/{id}/logs", get(stream_logs))
        .route("/api/v1/runs/{id}/log", get(get_run_log))
        .route_service("/", ServeFile::new("static/index.html"))
        .nest_service("/static", ServeDir::new("static"))
        .fallback("nothing to see")
        .with_state(app_state);

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.unwrap();
            println!("server shutdown now");
        })
        .await?;

    Ok(())
}

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::SqlitePool,
    pub runs: Arc<Mutex<HashMap<i64, broadcast::Sender<String>>>>,
}

impl FromRef<AppState> for sqlx::SqlitePool {
    fn from_ref(input: &AppState) -> Self {
        input.db.clone()
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn list_jobs(State(db): State<sqlx::SqlitePool>) -> impl IntoResponse {
    Json(job::get_jobs(&db).await.unwrap())
}

async fn register_job(
    State(db): State<sqlx::SqlitePool>,
    Json(input): Json<job::NewJob>,
) -> impl IntoResponse {
    if let Err(e) = input.is_valid() {
        return (StatusCode::BAD_REQUEST, e.to_string());
    }

    let job::NewJob {
        name,
        path,
        description,
    } = input;

    let id = job::put_job(&db, &name, &path, &description)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(|e| e.is_unique_violation())
            {
                (
                    StatusCode::CONFLICT,
                    String::from("Job is already registered"),
                )
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    String::from("Failed to register job"),
                )
            }
        })
        .unwrap();

    (
        StatusCode::CREATED,
        serde_json::json!({"id": id}).to_string(),
    )
}

async fn run_job(State(state): State<AppState>, Path(job_id): Path<i64>) -> impl IntoResponse {
    // db jobs
    let job = match sqlx::query_as::<_, job::Job>("SELECT * FROM jobs WHERE id = ?")
        .bind(job_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(job)) => job,
        Ok(None) => {
            return (StatusCode::NOT_FOUND, String::from("Job not found"));
        }
        Err(error) => {
            eprintln!("{error}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("Server error"),
            );
        }
    };

    // db jobruns
    let run_id = match sqlx::query_scalar::<_, i64>(
        r#"
        INSERT INTO jobruns (job_id, "trigger", status)
        VALUES (?, 'manual', 'queued')
        RETURNING id
        "#,
    )
    .bind(job_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            eprintln!("{error}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("Fail to update db"),
            );
        }
    };

    let log_path = format!("logs/jobrun-{run_id}.log");
    if let Err(e) = sqlx::query("UPDATE jobruns SET log_path = ? WHERE id = ?")
        .bind(&log_path)
        .bind(run_id)
        .execute(&state.db)
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }

    // broadcast
    let (tx, _) = broadcast::channel::<String>(256);
    state.runs.lock().await.insert(run_id, tx.clone());

    let db = state.db.clone();
    let runs = Arc::clone(&state.runs);
    let path = PathBuf::from(&log_path);

    let job_for_task = job.clone();

    tokio::spawn(async move {
        let started_at = now_ms();
        let _ = sqlx::query("UPDATE jobruns SET status = 'running', started_at = ? WHERE id = ?")
            .bind(started_at)
            .bind(run_id)
            .execute(&db)
            .await;

        let res = job_for_task.run(tx.clone(), path).await;
        let finished_at = now_ms();

        let (status, msg) = match res {
            Ok(exit_status) if exit_status.success() => ("success", "Job completed successfully"),
            Ok(_) => ("failed", "Job exited with an error"),
            Err(_) => ("failed", "Failed to execute job"),
        };

        let _ = sqlx::query(
            r#"
            UPDATE jobruns
            SET status = ?, finished_at = ?, duration_ms = ?
            WHERE id = ?
            "#,
        )
        .bind(status)
        .bind(finished_at)
        .bind(finished_at - started_at)
        .bind(run_id)
        .execute(&db)
        .await;

        let _ = tx.send(msg.to_string());
        runs.lock().await.remove(&run_id);
    });

    (
        StatusCode::ACCEPTED,
        serde_json::json!({
            "run_id": run_id,
            "log_path": log_path,
            "status": "queued"
        })
        .to_string(),
    )
}

async fn stream_logs(State(state): State<AppState>, Path(run_id): Path<i64>) -> impl IntoResponse {
    // job completed before axum sse connects to browser
    // tx.subscribe for running jobs
    let rx = {
        let runs = state.runs.lock().await;
        runs.get(&run_id).map(|tx| tx.subscribe())
    };

    // check job status in db
    let res = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT status, log_path FROM jobruns WHERE id = ?",
    )
    .bind(run_id)
    .fetch_optional(&state.db)
    .await;

    let (status, log_path) = match res {
        Ok(Some(x)) => x,
        Ok(None) => {
            return (StatusCode::NOT_FOUND, String::from("No such job")).into_response();
        }
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    };

    // serve logfile if job finished
    if status == "success" || status == "failed" || status == "cancelled" {
        let Some(path) = log_path else {
            return (StatusCode::NOT_FOUND, String::from("No log path")).into_response();
        };

        let contents = match tokio::fs::read_to_string(path).await {
            Ok(x) => x,
            Err(e) => {
                return (StatusCode::NOT_FOUND, e.to_string()).into_response();
            }
        };

        /*
        let events = stream::iter(vec![Ok::<Event, Infallible>( Event::default().event("log").data(contents),)]);
        */
        let events = stream::iter(vec![Ok::<Event, Infallible>(
            Event::default().data(contents),
        )]);
        return Sse::new(events).into_response();
    }

    // stream log if job running
    let Some(rx) = rx else {
        return (StatusCode::NOT_FOUND, String::from("No active job stream")).into_response();
    };

    let events = stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(msg) => Some((Ok::<Event, Infallible>(Event::default().data(msg)), rx)),
            Err(broadcast::error::RecvError::Lagged(count)) => Some((
                Ok(Event::default().comment(format!("Skipped {count} messages"))),
                rx,
            )),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    });

    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn get_run_log(State(state): State<AppState>, Path(run_id): Path<i64>) -> impl IntoResponse {
    let log_path =
        sqlx::query_scalar::<_, Option<String>>("SELECT log_path FROM jobruns WHERE id = ?")
            .bind(run_id)
            .fetch_optional(&state.db)
            .await;

    let log_path = match log_path {
        Ok(Some(Some(x))) => x,
        Ok(_) => return (StatusCode::NOT_FOUND, String::from("No such job")),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    match tokio::fs::read_to_string(log_path).await {
        Ok(x) => (StatusCode::OK, x),
        Err(_) => (StatusCode::NOT_FOUND, String::from("Fail to read log")),
    }
}
