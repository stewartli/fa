mod db;
mod job;
mod server;
mod watch;

pub use server::start_server;

type AppResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const MAIN_FILES: [&str; 5] = ["entry.R", "entry.py", "report.qmd", "app.R", "app.py"];
