use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use tower_http::services::{ServeDir, ServeFile};

use crate::{db, job};

pub async fn start_server() -> std::io::Result<()> {
    let db = db::init_db().await.map_err(std::io::Error::other)?;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;

    let app = Router::new()
        .route("/health", get(async || "running ok"))
        .route("/api/v1/job", get(list_jobs).post(register_job))
        .route_service("/", ServeFile::new("static/index.html"))
        .nest_service("/static", ServeDir::new("static"))
        .fallback("nothing to see")
        .with_state(db);

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.unwrap();
        })
        .await?;

    Ok(())
}

async fn list_jobs(State(db): State<sqlx::SqlitePool>) -> impl IntoResponse {
    Json(job::get_jobs(&db).await.unwrap())
}

async fn register_job(
    State(db): State<sqlx::SqlitePool>,
    Json(input): Json<job::NewJob>,
) -> impl IntoResponse {
    match input.is_valid() {
        Ok(_) => println!("valid new job"),
        Err(x) => eprintln!("invalid new job: {x}"),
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
