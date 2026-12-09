use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch06_event_loop::client::query;
use ch06_event_loop::protocol::{read_message, write_message};

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch06_server"))
            .args(["--port", "0"])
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
fn echoes_one_request() {
    let server = TestServer::start();
    let mut stream = server.connect();
    let reply = query(&mut stream, b"hello").unwrap();
    assert_eq!(reply, b"hello");
}

#[test]
fn handles_pipelined_requests_in_one_read() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let mut wire = Vec::new();
    for message in [b"one".as_slice(), b"two", b"three"] {
        write_message(&mut wire, message).unwrap();
    }
    stream.write_all(&wire).unwrap();

    for expected in [b"one".as_slice(), b"two", b"three"] {
        assert_eq!(read_message(&mut stream).unwrap(), expected);
    }
}

#[test]
fn handles_a_message_larger_than_the_read_buffer() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let payload = vec![b'z'; 1 << 20];
    write_message(&mut stream, &payload).unwrap();
    assert_eq!(read_message(&mut stream).unwrap(), payload);
}
