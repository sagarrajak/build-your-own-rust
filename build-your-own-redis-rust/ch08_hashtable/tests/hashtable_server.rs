use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch08_hashtable::client::query;
use ch08_hashtable::request::{RES_NX, RES_OK};

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch08_server"))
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
fn many_keys_survive_rehashing_over_the_wire() {
    let server = TestServer::start();
    let mut stream = server.connect();

    for i in 0..1500 {
        let key = format!("key-{i}");
        let value = format!("value-{i}");
        let reply = query(&mut stream, &[b"set", key.as_bytes(), value.as_bytes()]).unwrap();
        assert_eq!(reply.status, RES_OK);
    }

    for i in 0..1500 {
        let key = format!("key-{i}");
        let value = format!("value-{i}");
        let reply = query(&mut stream, &[b"get", key.as_bytes()]).unwrap();
        assert_eq!(reply.status, RES_OK);
        assert_eq!(reply.data, value.as_bytes());
    }

    for i in (0..1500).step_by(2) {
        let key = format!("key-{i}");
        let reply = query(&mut stream, &[b"del", key.as_bytes()]).unwrap();
        assert_eq!(reply.status, RES_OK);
    }

    for i in 0..1500 {
        let key = format!("key-{i}");
        let reply = query(&mut stream, &[b"get", key.as_bytes()]).unwrap();
        if i % 2 == 0 {
            assert_eq!(reply.status, RES_NX);
        } else {
            assert_eq!(reply.status, RES_OK);
        }
    }
}
