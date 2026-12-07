mod config;

fn main() {
    let _config = match config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("news-bulletin: cannot start: {e}");
            std::process::exit(78); // EX_CONFIG
        }
    };
    // Routes, /healthz and /metrics are added by later items.
}
