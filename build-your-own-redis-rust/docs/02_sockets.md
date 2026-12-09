# 02 — Socket Programming

Original chapter: <https://build-your-own.org/redis/02_intro_sockets.html>

## The one idea that matters

TCP is a **byte stream**, not a message queue. A `send()` on one side does not
correspond to one `recv()` on the other. The application protocol is
responsible for turning the stream into messages.

```mermaid
flowchart LR
    A[client object] -->|serialize| B[bytes]
    B -->|TCP stream, arbitrary chunks| C[kernel buffers]
    C -->|read arbitrary chunks| D[bytes]
    D -->|parse| E[server object]
```

Consequences:

- `read()` can return fewer bytes than requested even when there is no error.
- One `read()` can contain several requests, or half of one request.
- A parser must buffer data until it has a complete frame.
- Message boundaries must be encoded in the protocol (length prefix or
  delimiter plus escaping).

## Layers we actually use

| Layer | Job | Rust surface |
|-------|-----|--------------|
| IP | small packets, addressing | hidden by `std::net` |
| TCP/UDP + port | multiplexing, reliable ordered bytes for TCP | `TcpListener`, `TcpStream` |
| Application | message boundaries, serialization | our `protocol`/`request` modules |

UDP is packet-based, but it is not reliable or ordered. We use TCP, like the
real Redis.

## Socket API mapping

| C | Rust |
|---|------|
| `socket(AF_INET, SOCK_STREAM, 0)` | `TcpListener::bind` / `TcpStream::connect` |
| `bind` + `listen` | `TcpListener::bind` |
| `accept` | `TcpListener::accept` |
| `connect` | `TcpStream::connect` |
| `read` / `write` | `Read::read` / `Write::write` |
| `send` / `recv` | same `Read`/`Write` traits |
| `fcntl(O_NONBLOCK)` | `set_nonblocking(true)` |
| `errno == EAGAIN` | `ErrorKind::WouldBlock` |
| `errno == EINTR` | `ErrorKind::Interrupted` |
| `close` | dropping the stream |
| `SO_REUSEADDR` | set by `TcpListener::bind` on Unix |
| `TCP_NODELAY` | `TcpStream::set_nodelay(true)` |

## Blocking vs non-blocking

A blocking `read()` waits until at least one byte is available. A non-blocking
`read()` returns immediately with `WouldBlock` when the kernel receive buffer
is empty. The event loop uses the second form: `poll()` says which sockets are
ready, then the loop calls `read`/`write` only on those.

```mermaid
sequenceDiagram
    participant C as Client
    participant K as Kernel
    participant S as Server
    C->>K: send("hello")
    K->>S: poll() reports readable
    S->>K: read() -> "hello"
    S->>S: parse + process
    S->>K: write("world")
    K->>C: deliver "world"
```

## Why not just use a bigger buffer

A bigger buffer reduces the number of syscalls but does not remove the need
for framing. A request may be larger than any fixed buffer, and a single read
may contain an arbitrary number of complete messages. The parser must loop
until it runs out of complete frames.

## What the Rust code does

- `ch03_tcp`: one blocking `read` and one `write`, no framing.
- `ch04_protocol`: four-byte length prefix; `read_full` loops until the exact
  number of bytes arrives.
- `ch06_event_loop`: non-blocking sockets, `poll`, and per-connection input and
  output buffers.
- `ch12_timer` onward: `poll` also takes a timeout so idle connections can be
  closed.
