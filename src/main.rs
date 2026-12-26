fn main() {
    let mut input = std::env::args().skip(1);
    match input.next().as_deref() {
        Some("serve") => {
            let rt = tokio::runtime::Runtime::new().unwrap();
            if let Err(x) = rt.block_on(fa::start_server()) {
                eprintln!("server error: {x}");
            }
        }
        Some("list") => println!("list all jobs"),
        Some("watch") => println!("watch job entry.R"),
        _ => println!("unsupported job"),
    }
}
