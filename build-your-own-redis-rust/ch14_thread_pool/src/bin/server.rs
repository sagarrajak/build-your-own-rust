use ch14_thread_pool::server;

fn main() -> std::io::Result<()> {
    let mut port = 1234u16;
    let mut idle_timeout_ms = server::default_idle_timeout_ms();
    let mut threads = 4usize;

    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                port = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1234);
            }
            "--idle-timeout-ms" => {
                i += 1;
                idle_timeout_ms = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(idle_timeout_ms);
            }
            "--threads" => {
                i += 1;
                threads = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(4);
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    server::run(&format!("0.0.0.0:{port}"), idle_timeout_ms, threads)
}
