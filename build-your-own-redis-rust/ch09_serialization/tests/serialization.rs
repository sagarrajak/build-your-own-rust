use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch09_serialization::client::query;
use ch09_serialization::value::Value;

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch09_server"))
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
fn typed_responses_over_the_wire() {
    let server = TestServer::start();
    let mut stream = server.connect();

    assert_eq!(
        query(&mut stream, &[b"set", b"foo", b"bar"]).unwrap(),
        Value::Nil
    );
    assert_eq!(
        query(&mut stream, &[b"get", b"foo"]).unwrap(),
        Value::Str(b"bar".to_vec())
    );
    assert_eq!(
        query(&mut stream, &[b"get", b"missing"]).unwrap(),
        Value::Nil
    );
    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(1));

    let Value::Arr(keys) = query(&mut stream, &[b"keys"]).unwrap() else {
        panic!("expected array");
    };
    assert_eq!(keys, vec![Value::Str(b"foo".to_vec())]);

    assert_eq!(
        query(&mut stream, &[b"del", b"foo"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        query(&mut stream, &[b"del", b"foo"]).unwrap(),
        Value::Int(0)
    );
    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(0));
}

#[test]
fn error_is_a_typed_value() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let Value::Err { code, msg } = query(&mut stream, &[b"wat"]).unwrap() else {
        panic!("expected error");
    };
    assert_eq!(code, ch09_serialization::value::ERR_UNKNOWN);
    assert!(!msg.is_empty());
}
