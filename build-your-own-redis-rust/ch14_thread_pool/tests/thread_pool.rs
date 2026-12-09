use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch14_thread_pool::client::query;
use ch14_thread_pool::value::Value;

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch14_server"))
            .args([
                "--port",
                "0",
                "--idle-timeout-ms",
                "10000",
                "--threads",
                "4",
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
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn fill_zset(stream: &mut TcpStream, key: &[u8], members: usize) {
    for i in 0..members {
        let name = format!("member-{i}");
        assert_eq!(
            query(stream, &[b"zadd", key, b"1", name.as_bytes()]).unwrap(),
            Value::Int(1)
        );
    }
}

#[test]
fn unlink_removes_a_large_zset_without_blocking_the_server() {
    let server = TestServer::start();
    let mut stream = server.connect();

    fill_zset(&mut stream, b"big", 1500);
    assert_eq!(
        query(&mut stream, &[b"zcard", b"big"]).unwrap(),
        Value::Int(1500)
    );

    assert_eq!(
        query(&mut stream, &[b"unlink", b"big"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(query(&mut stream, &[b"dbsize"]).unwrap(), Value::Int(0));
    assert_eq!(
        query(&mut stream, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );
    assert_eq!(
        query(&mut stream, &[b"unlink", b"big"]).unwrap(),
        Value::Int(0)
    );
}

#[test]
fn del_also_handles_a_large_zset() {
    let server = TestServer::start();
    let mut stream = server.connect();

    fill_zset(&mut stream, b"big", 1200);
    assert_eq!(
        query(&mut stream, &[b"del", b"big"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        query(&mut stream, &[b"zcard", b"big"]).unwrap(),
        Value::Int(0)
    );
    assert_eq!(
        query(&mut stream, &[b"ping"]).unwrap(),
        Value::Str(b"PONG".to_vec())
    );
}

#[test]
fn all_command_families_still_work_together() {
    let server = TestServer::start();
    let mut stream = server.connect();

    query(&mut stream, &[b"set", b"greeting", b"hello"]).unwrap();
    assert_eq!(
        query(&mut stream, &[b"get", b"greeting"]).unwrap(),
        Value::Str(b"hello".to_vec())
    );

    query(&mut stream, &[b"zadd", b"board", b"1", b"a"]).unwrap();
    query(&mut stream, &[b"zadd", b"board", b"2", b"b"]).unwrap();
    let Value::Arr(items) =
        query(&mut stream, &[b"zquery", b"board", b"0", b"", b"0", b"10"]).unwrap()
    else {
        panic!("expected array");
    };
    assert_eq!(items.len(), 4);

    query(&mut stream, &[b"expire", b"greeting", b"100"]).unwrap();
    assert_eq!(
        query(&mut stream, &[b"persist", b"greeting"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        query(&mut stream, &[b"ttl", b"greeting"]).unwrap(),
        Value::Int(-1)
    );
}
