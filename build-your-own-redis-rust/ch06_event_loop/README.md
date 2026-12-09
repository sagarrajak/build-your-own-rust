# 06 — Event Loop

Original chapters:
[Part 1](https://build-your-own.org/redis/06_event_loop_impl.html) ·
[Part 2](https://build-your-own.org/redis/06b_event_loop_more.html)

## What this crate adds

A single-threaded event loop over `poll(2)`:

- non-blocking listening and connection sockets;
- per-connection `incoming` and `outgoing` buffers;
- `want_read` / `want_write` / `want_close` state;
- pipelined request parsing;
- optimistic writes;
- a buffer that compacts its dead prefix.

```mermaid
flowchart TD
    A[build pollfd list] --> B[poll with optional timeout]
    B --> C{listener readable?}
    C -->|yes| D[accept all pending connections]
    C -->|no| E[connection events]
    D --> E
    E --> F{readable?}
    F -->|yes| G[read, append, parse loop]
    G --> H{output?}
    H -->|yes| I[try write immediately]
    F -->|no| J{writable + want_write?}
    I --> J
    J -->|yes| K[write, consume output]
    K --> L{error or want_close?}
    L -->|yes| M[drop connection]
    L -->|no| A
```

## State

```text
Conn {
    stream, want_read, want_write, want_close,
    incoming: Buffer, outgoing: Buffer
}
```

Connections are stored in `Vec<Option<Conn>>` indexed by fd. The event loop
rebuilds the `pollfd` list each iteration from the `want_*` flags.

## Pipelining

A client may send several requests before reading any response. The server
must parse **all complete frames** in the input buffer, not just one:

```rust
while try_one_request(conn) {}
```

`try_one_request` returns `false` when the buffer has only a partial frame.
This is the fix for the "pipeline is stuck" bug described in chapter 06b.

## Optimistic write

After reading a request, the peer is normally waiting for the response, so the
socket is usually writable. The loop tries the write immediately. If it gets
`WouldBlock`, `want_write` stays set and `poll` will report `POLLOUT` later.
This saves one loop iteration per request.

## Run

```bash
cargo run -p ch06_event_loop --bin ch06_server
cargo run -p ch06_event_loop --bin ch06_client -- 127.0.0.1:1234 hello1 hello2
```

The server echoes each framed message.

## Tests

```bash
cargo test -p ch06_event_loop
```

- one echo;
- three pipelined messages in one write;
- a 1 MiB message that spans many 64 KiB reads and many partial writes.

## Rust notes

- `nix::poll::poll` borrows the sockets through `PollFd`. The code copies the
  `(fd, revents)` pairs into a vector before mutating the connection table, so
  the borrow ends at the right time.
- `PollTimeout::NONE` blocks forever; chapter 12 uses a real timeout.
- `ErrorKind::WouldBlock` and `ErrorKind::Interrupted` are not errors.
- `TCP_NODELAY` is set on accepted connections. Without it, small
  request/response messages can stall on Nagle + delayed ACK.
