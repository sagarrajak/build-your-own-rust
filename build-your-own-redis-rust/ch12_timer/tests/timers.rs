use std::io::{BufRead, BufReader, Read};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use ch12_timer::client::query;
use ch12_timer::value::Value;

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start(idle_timeout_ms: u64) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch12_server"))
            .args([
                "--port",
                "0",
                "--idle-timeout-ms",
                &idle_timeout_ms.to_string(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn server");

        let stdout = child.stdout.take().expect("server stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("read listening line");
        let addr = line
            .trim()
            .strip_prefix("listening on ")
            .expect("listening line")
            .replace("0.0.0.0", "127.0.0.1");

        Self { child, addr }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(&self.addr).expect("connect");
        stream.set_nodelay(true).expect("TCP_NODELAY");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        stream
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn idle_connection_is_closed() {
    let server = TestServer::start(200);
    let mut stream = server.connect();

    // Prove the socket works first.
    assert_eq!(
        query(&mut stream, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );

    thread::sleep(Duration::from_millis(500));

    let mut buf = [0u8; 1];
    let n = stream.read(&mut buf).expect("read after idle timeout");
    assert_eq!(n, 0, "server should close the idle connection");
}

#[test]
fn active_connection_is_kept_alive() {
    let server = TestServer::start(300);
    let mut stream = server.connect();

    for _ in 0..5 {
        assert_eq!(
            query(&mut stream, &[b"ping"]).unwrap(),
            Value::Str(b"PONG".to_vec())
        );
        thread::sleep(Duration::from_millis(100));
    }

    assert_eq!(
        query(&mut stream, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );
}

#[test]
fn closing_idle_connections_does_not_break_new_ones() {
    let server = TestServer::start(150);
    let mut idle_streams = Vec::new();
    for _ in 0..3 {
        idle_streams.push(server.connect());
    }

    thread::sleep(Duration::from_millis(400));

    let mut fresh = server.connect();
    assert_eq!(
        query(&mut fresh, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );

    for stream in &mut idle_streams {
        let mut buf = [0u8; 1];
        let n = stream.read(&mut buf).unwrap_or(0);
        assert_eq!(n, 0);
    }
}
