fn main() {
    let mut input = std::env::args().skip(1);
    match input.next().as_deref() {
        Some("serve") => {
            let rt = tokio::runtime::Runtime::new().unwrap();
            if let Err(x) = rt.block_on(fa::start_server()) {
                eprintln!("Server error: {x}");
            }
        }
        Some("init") => match input.next().as_deref() {
            Some("bash") => fa::init_bash(),
            Some(x) => eprintln!("Unsupported shell '{x}'"),
            None => eprintln!("Usage: eval \"$(fa init bash)\""),
        },
        Some("watch") => {
            let res = std::env::var_os("FA_JOB_CWD")
                .map(std::path::PathBuf::from)
                .map(|d| (d, "current"))
                .or_else(|| {
                    std::env::var_os("FA_LAST_JOB_CWD")
                        .map(std::path::PathBuf::from)
                        .map(|d| (d, "last visited"))
                });

            match res {
                Some((name, src)) => println!("Watch job in {} ({src})", name.display()),
                None => {
                    eprintln!("error: not job folder with entry.R or entry.py");
                    std::process::exit(1);
                }
            }
        }
        _ => println!("Unsupported cmd"),
    }
}
