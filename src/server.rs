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
        IntoResponse, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::stream;
use tokio::{
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    sync::{Mutex, MutexGuard, broadcast},
    time::sleep,
};
use tower_http::services::{ServeDir, ServeFile};

use crate::{db, job};

pub async fn start_server() -> std::io::Result<()> {
    let db = db::init_db().await.map_err(std::io::Error::other)?;

    let jobs_dir = std::env::var("FA_JOB_DIR").map_err(std::io::Error::other)?;
    job::discover_jobs(&db, std::path::Path::new(&jobs_dir))
        .await
        .map_err(std::io::Error::other)?;

    let app_state = AppState {
        db,
        runs: Arc::new(Mutex::new(HashMap::new())),
        dashboards: Arc::new(Mutex::new(HashMap::new())),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;

    let app = Router::new()
        .route("/health", get(async || "running ok"))
        .route("/api/v1/job", get(list_jobs).post(register_job))
        .route("/api/v1/job/{id}/run", post(run_job))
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
        return (StatusCode::BAD_REQUEST, e.to_string());
    }

    let job::NewJob {
        name,
        path,
        description,
    } = input;

    let id = job::put_job(&db, &name, &path, &description)
        .await
        .map_err(|e| match e {
            x if x
                .as_database_error()
                .is_some_and(|y| y.is_unique_violation()) =>
            {
                (
                    StatusCode::CONFLICT,
                    String::from("Job is already registered"),
                )
            }
            _ => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("Failed to register job"),
            ),
        })
        .unwrap();

    (
        StatusCode::CREATED,
        serde_json::json!({"id": id}).to_string(),
    )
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

    // broadcast, sse, js EventSource
    let (tx, _) = broadcast::channel::<String>(256);
    state.runs.lock().await.insert(run_id, tx.clone());

    let db = state.db.clone();
    let runs = Arc::clone(&state.runs);
    let path = PathBuf::from(&log_path);

    tokio::spawn(async move {
        let started_at = now_ms();
        let _ = job::start_run(&db, run_id, started_at).await;
        let res = njob.run(tx.clone(), path).await;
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

        let events = stream::iter(vec![Ok::<Event, Infallible>(
            Event::default().data(contents),
        )]);

        return Sse::new(events).into_response();
    }

    // stream log if job running
    let Some(rx) = rx else {
        return (StatusCode::NOT_FOUND, String::from("No active job stream")).into_response();
    };

    let events = stream::unfold(rx, |mut r| async move {
        match r.recv().await {
            Ok(msg) => Some((Ok::<Event, Infallible>(Event::default().data(msg)), r)),
            Err(broadcast::error::RecvError::Lagged(x)) => Some((
                Ok(Event::default().comment(format!("Skipped {x} messages"))),
                r,
            )),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    });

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

    let mut cmd = if app_file.extension().is_some_and(|x| x == "R") {
        let r_expr = format!(
            "shiny::runApp(appDir = {}, host = '127.0.0.1', port = {port}, launch.browser = FALSE)",
            r_string(&njob.path)
        );

        let mut cmd = Command::new("Rscript");
        cmd.arg("-e").arg(r_expr);
        cmd
    } else {
        let mut cmd = Command::new("python3");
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
        cmd
    };

    cmd.current_dir(&njob.path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.as_std_mut().creation_flags(0x08000000);
    }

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
