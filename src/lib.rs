mod db;
mod job;
mod server;
pub use server::start_server;

use tokio::process::Command;

// FIXME: impl AppErr{}
#[allow(unused)]
type AppResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[allow(unused)]
const WIN_CONSOLE: u32 = 0x08000000;

const MAIN_FILES: [&str; 5] = ["entry.R", "entry.py", "report.qmd", "app.R", "app.py"];
const FA_ENV: &str = "FA_JOB_DIR";

fn invalid_entry_file(x: &std::path::Path) -> bool {
    let has_r = x.join("entry.R").is_file();
    let has_python = x.join("entry.py").is_file();
    has_r == has_python
}

fn get_cmd(file: &std::path::Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = if file.extension().is_some_and(|x| x == "qmd") {
        Command::new("quarto")
    } else if file.extension().is_some_and(|x| x == "R") {
        Command::new("Rscript")
    } else {
        #[cfg(target_os = "windows")]
        let python = "python";
        #[cfg(not(target_os = "windows"))]
        let python = "python3";
        Command::new(python)
    };

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.as_std_mut().creation_flags(WIN_CONSOLE);
    }

    cmd
}
