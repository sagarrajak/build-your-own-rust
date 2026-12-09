# 03 — TCP Server and Client

Original chapter: <https://build-your-own.org/redis/03_hello_cs.html>

## What this crate does

The smallest possible TCP pair:

- the server binds `0.0.0.0:1234`, accepts one connection, reads once,
  prints the bytes, and writes `world`;
- the client connects, writes `hello`, reads once, and prints the reply.

This is deliberately incomplete. A single `read`/`write` is not a protocol,
and the server serves one connection at a time. Chapter 04 adds framing and
chapter 06 adds concurrency.

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Server
    S->>S: TcpListener::bind
    C->>S: connect
    C->>S: write("hello")
    S->>S: read once
    S-->>C: write("world")
    S->>S: drop connection
```

## Run

```bash
cargo run -p ch03_tcp --bin ch03_server
# another terminal
cargo run -p ch03_tcp --bin ch03_client
```

Expected:

```text
client says: hello     # server terminal
server says: world     # client terminal
```

## Rust notes

- `TcpListener::incoming()` is a blocking accept loop.
- `TcpStream::read` returns however many bytes are available, up to the buffer
  length. It is not guaranteed to return the whole message.
- The client uses `write_all` so the whole `hello` is written; the server uses
  a single `read` because that is the chapter's lesson.
- Binding port `1234` fails if the port is in use. The later chapters accept
  `--port 0` for tests; this small demo keeps the book's fixed port.

## Files

- `src/bin/server.rs`
- `src/bin/client.rs`
