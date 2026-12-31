use std::{
    collections::HashMap,
    convert::Infallible,
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{FromRef, Path, State},
    http::StatusCode,
    response::{
        IntoResponse, Redirect, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::stream;
use tokio::{
    net::{TcpListener, TcpStream},
    process::Child,
    sync::{Mutex, MutexGuard, broadcast},
    time::sleep,
};
use tower_http::services::{ServeDir, ServeFile};

use crate::{db, job};

pub async fn start_server() -> std::io::Result<()> {
    let db = db::init_db().await.map_err(std::io::Error::other)?;

    if let Some(x) = std::env::var_os(crate::FA_ENV).as_deref() {
        job::discover_jobs(&db, std::path::Path::new(x))
            .await
            .map_err(std::io::Error::other)?;
    }

    let app_state = AppState {
        db,
        runs: Arc::new(Mutex::new(HashMap::new())),
        dashboards: Arc::new(Mutex::new(HashMap::new())),
    };

    let listener = tokio::net::TcpListener::bind(crate::FA_ADDR).await?;

    let app = Router::new()
        .route("/health", get(async || "running ok"))
        .route("/api/v1/history", get(get_history))
        .route("/api/v1/job", get(list_jobs).post(register_job))
        .route("/api/v1/job/{id}/run", post(run_job))
        .route("/api/v1/report/{id}", get(get_report))
        .nest_service("/reports", ServeDir::new("reports"))
        .route("/api/v1/job/{id}/dashboard", post(open_dashboard))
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

pub struct DashboardProcess {
    pub port: u16,
    pub child: Child,
}

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::SqlitePool,
    pub runs: Arc<Mutex<HashMap<i64, broadcast::Sender<String>>>>,
    pub dashboards: Arc<Mutex<HashMap<i64, DashboardProcess>>>,
}

impl FromRef<AppState> for sqlx::SqlitePool {
    fn from_ref(input: &AppState) -> Self {
        input.db.clone()
    }
}

async fn get_history(
    State(db): State<sqlx::SqlitePool>,
) -> Result<Json<job::JobRunHistory>, StatusCode> {
    let stats = job::stats_run(&db).await.map_err(|e| {
        eprintln!("History (jobrun) stats error: {e}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let recent_runs = job::recent_run(&db).await.map_err(|e| {
        eprintln!("History (jobrun) recent error: {e}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Json(job::JobRunHistory { stats, recent_runs }))
}

async fn get_report(
    State(db): State<sqlx::SqlitePool>,
    Path(run_id): Path<i64>,
) -> Result<Redirect, StatusCode> {
    match job::path_run(&db, run_id).await {
        Ok(Some((_job_path, status))) => {
            if status != "success" {
                Err(StatusCode::CONFLICT)
            } else {
                let report_path = crate::reports_dir()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                    .join(run_id.to_string())
                    .join("index.html");

                if !tokio::fs::try_exists(&report_path)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                {
                    return Err(StatusCode::NOT_FOUND);
                }

                Ok(Redirect::temporary(&format!(
                    "/reports/{run_id}/index.html"
                )))
            }
        }
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(x) => {
            eprintln!("Report lookup error: {x}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn list_jobs(State(db): State<sqlx::SqlitePool>) -> impl IntoResponse {
    if let Ok(res) = job::get_jobs(&db).await {
        Json(res)
    } else {
        Json(vec![])
    }
}

async fn register_job(
    State(db): State<sqlx::SqlitePool>,
    Json(input): Json<job::NewJob>,
) -> impl IntoResponse {
    if let Err(e) = input.is_valid() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        );
    }

    let job::NewJob {
        name,
        path,
        description,
    } = &input;

    let id = match job::put_job(&db, name, path, description).await {
        Ok(x) => x,
        Err(e) => {
            return if e
                .as_database_error()
                .is_some_and(|y| y.is_unique_violation())
            {
                (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({"error": "Job is already registered"})),
                )
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({"error": "Failed to register job"})),
                )
            };
        }
    };

    (StatusCode::CREATED, Json(serde_json::json!({"id": id})))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn run_job(State(state): State<AppState>, Path(job_id): Path<i64>) -> impl IntoResponse {
    let njob = match job::get_job(&state.db, job_id).await {
        Ok(Some(x)) => x,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error": "Job not found"})),
            );
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };

    let (run_id, log_path) = match job::put_run(&state.db, job_id).await {
        Ok(x) => x,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };

    // binary, broadcast, sse, js EventSource
    let (tx, _) = broadcast::channel::<String>(256);
    state.runs.lock().await.insert(run_id, tx.clone());

    let db = state.db.clone();
    let runs = Arc::clone(&state.runs);
    let path = PathBuf::from(&log_path);

    tokio::spawn(async move {
        let started_at = now_ms();
        let _ = job::start_run(&db, run_id, started_at).await;
        let res = njob.run(run_id, tx.clone(), path).await;
        let finished_at = now_ms();

        let (status, msg) = match res {
            Ok(x) if x.success() => ("success", "Job completed successfully"),
            Ok(_) => ("failed", "Job exited with an error"),
            Err(_) => ("failed", "Failed to execute job"),
        };

        let _ = job::finish_run(&db, run_id, status, finished_at, started_at).await;
        let _ = tx.send(msg.to_string());
        runs.lock().await.remove(&run_id);
    });

    (
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "run_id": run_id,
            "log_path": log_path,
            "status": "queued"
        })),
    )
}

fn done_event(status: &job::JobStatusKind) -> Event {
    let s = match status {
        job::JobStatusKind::Success => "success",
        job::JobStatusKind::Cancelled => "cancelled",
        _ => "failed",
    };
    Event::default().event("done").data(s)
}

async fn stream_logs(State(state): State<AppState>, Path(run_id): Path<i64>) -> impl IntoResponse {
    // tx.subscribe (running jobs) to avoid (job completed before axum sse connects browser)
    let rx = {
        let runs = state.runs.lock().await;
        runs.get(&run_id).map(|tx| tx.subscribe())
    };

    let job::JobRun {
        status, log_path, ..
    } = match job::status_run(&state.db, run_id).await {
        Ok(Some(x)) => x,
        Ok(None) => {
            return (StatusCode::NOT_FOUND, String::from("No such job")).into_response();
        }
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    };

    // serve logfile if job done
    if matches!(
        status,
        job::JobStatusKind::Success | job::JobStatusKind::Failed | job::JobStatusKind::Cancelled
    ) {
        let Some(path) = log_path else {
            return (StatusCode::NOT_FOUND, String::from("No log path")).into_response();
        };

        let contents = match tokio::fs::read_to_string(path).await {
            Ok(x) => x,
            Err(e) => {
                return (StatusCode::NOT_FOUND, e.to_string()).into_response();
            }
        };

        let events = stream::iter([
            Ok::<Event, Infallible>(Event::default().data(contents)),
            Ok(done_event(&status)),
        ]);

        return Sse::new(events).into_response();
    }

    // stream log if job running
    let Some(rx) = rx else {
        return (StatusCode::NOT_FOUND, String::from("No active job stream")).into_response();
    };

    let db = state.db.clone();
    let events = stream::unfold(Some(rx), move |r| {
        let db = db.clone();
        async move {
            let mut rx = r?;
            // stream::unfold only ends when the closure returns None
            match rx.recv().await {
                Ok(msg) => Some((
                    Ok::<Event, Infallible>(Event::default().data(msg)),
                    Some(rx),
                )),
                Err(broadcast::error::RecvError::Lagged(x)) => Some((
                    Ok(Event::default().comment(format!("Skipped {x} messages"))),
                    Some(rx),
                )),
                Err(broadcast::error::RecvError::Closed) => {
                    let ev = match job::status_run(&db, run_id).await {
                        Ok(Some(x)) => done_event(&x.status),
                        _ => Event::default().event("done").data("failed"),
                    };
                    Some((Ok(ev), None))
                }
            }
        }
    });

    // use futures::StreamExt; // for .chain()
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn get_run_log(
    State(db): State<sqlx::SqlitePool>,
    Path(run_id): Path<i64>,
) -> impl IntoResponse {
    let log_path = match job::log_run(&db, run_id).await {
        Ok(Some(Some(x))) => x,
        Ok(_) => return (StatusCode::NOT_FOUND, String::from("No such job")),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    match tokio::fs::read_to_string(log_path).await {
        Ok(x) => (StatusCode::OK, x),
        Err(_) => (StatusCode::NOT_FOUND, String::from("Fail to read log")),
    }
}

async fn open_dashboard(
    State(state): State<AppState>,
    Path(job_id): Path<i64>,
) -> impl IntoResponse {
    let njob = match job::get_job(&state.db, job_id).await {
        Ok(Some(x)) => x,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error": "Job not found"})),
            );
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };

    let app_files: Vec<PathBuf> = crate::MAIN_FILES
        .iter()
        .filter(|&&x| x == "app.R" || x == "app.py")
        .map(|name| PathBuf::from(&njob.path).join(name))
        .filter(|x| x.is_file())
        .collect();

    let app_file = match app_files.as_slice() {
        [] => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error": "No app dashboard found"})),
            );
        }
        [x] => x,
        _ => {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "Only one of app.R or app.py is required."
                })),
            );
        }
    };

    // existing running shiny app
    let mut dashboards = state.dashboards.lock().await;
    if let Some(x) = dashboards.get_mut(&job_id) {
        match x.child.try_wait() {
            Ok(None) => {
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "url": format!("http://127.0.0.1:{}", x.port)
                    })),
                );
            }
            _ => {
                dashboards.remove(&job_id);
            }
        }
    }

    // spawn a new shiny app
    spawn_shiny(njob, job_id, app_file, dashboards).await
}

async fn spawn_shiny(
    njob: job::Job,
    job_id: i64,
    app_file: &std::path::Path,
    mut dashboards: MutexGuard<'_, HashMap<i64, DashboardProcess>>,
) -> (StatusCode, Json<serde_json::Value>) {
    let port = match available_port().await {
        Ok(x) => x,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };

    let mut cmd = crate::get_cmd(app_file);
    if app_file.extension().is_some_and(|x| x == "R") {
        let r_expr = format!(
            "shiny::runApp(appDir = {}, host = '127.0.0.1', port = {port}, launch.browser = FALSE)",
            r_string(&njob.path)
        );
        cmd.arg("-e").arg(r_expr);
    } else {
        cmd.args([
            "-m",
            "shiny",
            "run",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "app.py",
        ]);
    };

    cmd.current_dir(&njob.path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(x) => x,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };

    // wait until shiny starts accepting connections
    let mut ready = false;
    for _ in 0..100 {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Err(_) => break,
            Ok(None) => {}
        }
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            ready = true;
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }

    if !ready {
        let _ = child.kill().await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": "Shiny dashboard failed to start"
            })),
        );
    }

    dashboards.insert(job_id, DashboardProcess { port, child });

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "url": format!("http://127.0.0.1:{port}")
        })),
    )
}

async fn available_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

fn r_string(x: &str) -> String {
    let escaped = x
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}
