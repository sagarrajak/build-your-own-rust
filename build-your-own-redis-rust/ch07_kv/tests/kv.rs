use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch07_kv::client::query;
use ch07_kv::protocol::{read_message, write_message};
use ch07_kv::request::{RES_ERR, RES_NX, RES_OK, encode_request, parse_response};

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch07_server"))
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
fn get_set_del_over_the_wire() {
    let server = TestServer::start();
    let mut stream = server.connect();

    assert_eq!(
        query(&mut stream, &[b"set", b"foo", b"bar"])
            .unwrap()
            .status,
        RES_OK
    );
    let reply = query(&mut stream, &[b"get", b"foo"]).unwrap();
    assert_eq!(reply.status, RES_OK);
    assert_eq!(reply.data, b"bar");

    assert_eq!(
        query(&mut stream, &[b"del", b"foo"]).unwrap().status,
        RES_OK
    );
    assert_eq!(
        query(&mut stream, &[b"get", b"foo"]).unwrap().status,
        RES_NX
    );
}

#[test]
fn unknown_command_returns_error_and_keeps_connection() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let reply = query(&mut stream, &[b"nope"]).unwrap();
    assert_eq!(reply.status, RES_ERR);

    let reply = query(&mut stream, &[b"set", b"k", b"v"]).unwrap();
    assert_eq!(reply.status, RES_OK);
}

#[test]
fn binary_keys_and_values_round_trip() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let key = [0u8, 1, 2, 255];
    let value = [255u8, 0, 7, 7, 0];
    assert_eq!(
        query(&mut stream, &[b"set", &key, &value]).unwrap().status,
        RES_OK
    );
    let reply = query(&mut stream, &[b"get", &key]).unwrap();
    assert_eq!(reply.data, value);
}

#[test]
fn pipelined_requests_are_answered_in_order() {
    let server = TestServer::start();
    let mut stream = server.connect();

    let requests: [&[&[u8]]; 4] = [
        &[b"set", b"a", b"1"],
        &[b"set", b"b", b"2"],
        &[b"get", b"a"],
        &[b"get", b"b"],
    ];

    let mut wire = Vec::new();
    for request in requests {
        write_message(&mut wire, &encode_request(request)).unwrap();
    }
    stream.write_all(&wire).unwrap();

    let replies: Vec<_> = (0..4)
        .map(|_| parse_response(&read_message(&mut stream).unwrap()).unwrap())
        .collect();
    assert_eq!(replies[0].status, RES_OK);
    assert_eq!(replies[1].status, RES_OK);
    assert_eq!(replies[2].data, b"1");
    assert_eq!(replies[3].data, b"2");
}
