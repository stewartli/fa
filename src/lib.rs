mod db;
mod job;
mod server;
pub use server::start_server;

use tokio::process::Command;

#[allow(unused)]
const WIN_CONSOLE: u32 = 0x08000000;

const MAIN_FILES: [&str; 5] = ["entry.R", "entry.py", "report.qmd", "app.R", "app.py"];
const FA_ADDR: &str = "127.0.0.1:8080";
const FA_ENV: &str = "FA_JOB_DIR";

fn invalid_entry_file(x: &std::path::Path) -> bool {
    let has_r = x.join("entry.R").is_file();
    let has_python = x.join("entry.py").is_file();
    has_r == has_python
}

fn get_cmd(file: impl AsRef<std::path::Path>) -> Command {
    let file = file.as_ref();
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

pub fn init_bash() {
    print!("{}", include_str!("../fs.sh"));
}

pub fn reports_dir() -> std::io::Result<std::path::PathBuf> {
    let res = std::env::current_dir()?.join("reports");
    std::fs::create_dir_all(&res)?;
    Ok(res)
}
