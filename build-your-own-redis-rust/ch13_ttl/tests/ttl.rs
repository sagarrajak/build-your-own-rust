use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use ch13_ttl::client::query;
use ch13_ttl::value::Value;

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch13_server"))
            .args(["--port", "0", "--idle-timeout-ms", "10000"])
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
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn expire_ttl_persist_over_the_wire() {
    let server = TestServer::start();
    let mut stream = server.connect();

    query(&mut stream, &[b"set", b"k", b"v"]).unwrap();
    assert_eq!(query(&mut stream, &[b"ttl", b"k"]).unwrap(), Value::Int(-1));
    assert_eq!(
        query(&mut stream, &[b"expire", b"k", b"1000"]).unwrap(),
        Value::Int(1)
    );

    let Value::Int(ttl) = query(&mut stream, &[b"ttl", b"k"]).unwrap() else {
        panic!("expected integer");
    };
    assert!(ttl > 0 && ttl <= 1000, "ttl={ttl}");

    assert_eq!(
        query(&mut stream, &[b"persist", b"k"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(query(&mut stream, &[b"ttl", b"k"]).unwrap(), Value::Int(-1));
    assert_eq!(
        query(&mut stream, &[b"persist", b"k"]).unwrap(),
        Value::Int(0)
    );
    assert_eq!(
        query(&mut stream, &[b"ttl", b"missing"]).unwrap(),
        Value::Int(-2)
    );
}

#[test]
fn expired_key_disappears() {
    let server = TestServer::start();
    let mut stream = server.connect();

    query(&mut stream, &[b"set", b"k", b"v"]).unwrap();
    query(&mut stream, &[b"expire", b"k", b"100"]).unwrap();
    thread::sleep(Duration::from_millis(300));

    assert_eq!(query(&mut stream, &[b"get", b"k"]).unwrap(), Value::Nil);
    assert_eq!(query(&mut stream, &[b"ttl", b"k"]).unwrap(), Value::Int(-2));
    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(0));
}

#[test]
fn set_clears_an_existing_ttl() {
    let server = TestServer::start();
    let mut stream = server.connect();

    query(&mut stream, &[b"set", b"k", b"old"]).unwrap();
    query(&mut stream, &[b"expire", b"k", b"100"]).unwrap();
    query(&mut stream, &[b"set", b"k", b"new"]).unwrap();
    thread::sleep(Duration::from_millis(300));

    assert_eq!(
        query(&mut stream, &[b"get", b"k"]).unwrap(),
        Value::Str(b"new".to_vec())
    );
    assert_eq!(query(&mut stream, &[b"ttl", b"k"]).unwrap(), Value::Int(-1));
}

#[test]
fn many_expirations_do_not_starve_the_event_loop() {
    let server = TestServer::start();
    let mut stream = server.connect();

    for i in 0..2500 {
        let key = format!("k{i}");
        query(&mut stream, &[b"set", key.as_bytes(), b"v"]).unwrap();
        query(&mut stream, &[b"expire", key.as_bytes(), b"1000"]).unwrap();
    }
    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(2500));

    thread::sleep(Duration::from_millis(1500));

    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(0));
    assert_eq!(
        query(&mut stream, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );
}
