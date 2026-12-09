use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use ch11_zset::client::query;
use ch11_zset::value::{ERR_WRONGTYPE, Value};

struct TestServer {
    child: Child,
    addr: String,
}

impl TestServer {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ch11_server"))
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

fn names(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|value| match value {
            Value::Str(bytes) => Some(String::from_utf8(bytes.clone()).unwrap()),
            _ => None,
        })
        .collect()
}

#[test]
fn zset_commands_over_the_wire() {
    let server = TestServer::start();
    let mut stream = server.connect();

    for (name, score) in [("alice", "10"), ("bob", "20"), ("carol", "15")] {
        assert_eq!(
            query(
                &mut stream,
                &[b"zadd", b"board", score.as_bytes(), name.as_bytes()]
            )
            .unwrap(),
            Value::Int(1)
        );
    }

    let Value::Arr(items) =
        query(&mut stream, &[b"zquery", b"board", b"0", b"", b"0", b"10"]).unwrap()
    else {
        panic!("expected array");
    };
    assert_eq!(names(&items), vec!["alice", "carol", "bob"]);
    assert_eq!(items[1], Value::Dbl(10.0));
    assert_eq!(items[3], Value::Dbl(15.0));
    assert_eq!(items[5], Value::Dbl(20.0));

    assert_eq!(
        query(&mut stream, &[b"zrank", b"board", b"carol"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        query(&mut stream, &[b"zscore", b"board", b"bob"]).unwrap(),
        Value::Dbl(20.0)
    );
    assert_eq!(
        query(&mut stream, &[b"zrem", b"board", b"carol"]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        query(&mut stream, &[b"zcard", b"board"]).unwrap(),
        Value::Int(2)
    );
}

#[test]
fn updating_a_score_moves_the_member() {
    let server = TestServer::start();
    let mut stream = server.connect();

    for (name, score) in [("a", "1"), ("b", "2"), ("c", "3")] {
        query(
            &mut stream,
            &[b"zadd", b"z", score.as_bytes(), name.as_bytes()],
        )
        .unwrap();
    }
    assert_eq!(
        query(&mut stream, &[b"zadd", b"z", b"0", b"b"]).unwrap(),
        Value::Int(0)
    );

    let Value::Arr(items) =
        query(&mut stream, &[b"zquery", b"z", b"-inf", b"", b"0", b"10"]).unwrap()
    else {
        panic!("expected array");
    };
    assert_eq!(names(&items), vec!["b", "a", "c"]);
}

#[test]
fn wrong_type_is_reported() {
    let server = TestServer::start();
    let mut stream = server.connect();

    query(&mut stream, &[b"set", b"k", b"v"]).unwrap();
    let reply = query(&mut stream, &[b"zadd", b"k", b"1", b"a"]).unwrap();
    assert!(matches!(
        reply,
        Value::Err {
            code: ERR_WRONGTYPE,
            ..
        }
    ));
}

#[test]
fn many_members_survive_rehashing_and_rebalancing() {
    let server = TestServer::start();
    let mut stream = server.connect();

    for i in 0..500 {
        let name = format!("m{i:03}");
        let score = format!("{}", i % 37);
        query(
            &mut stream,
            &[b"zadd", b"z", score.as_bytes(), name.as_bytes()],
        )
        .unwrap();
    }
    assert_eq!(
        query(&mut stream, &[b"zcard", b"z"]).unwrap(),
        Value::Int(500)
    );

    for i in 0..500 {
        let name = format!("m{i:03}");
        let expected = (i % 37) as f64;
        assert_eq!(
            query(&mut stream, &[b"zscore", b"z", name.as_bytes()]).unwrap(),
            Value::Dbl(expected)
        );
    }
}
