# 04 — Request-Response Protocol

Original chapter: <https://build-your-own.org/redis/04_proto.html>

## What this crate adds

A message boundary:

```text
+-----------+----------------------+
| len: u32  | payload (len bytes)  |
+-----------+----------------------+
```

The server can now handle many requests on one connection. Each request gets
one response (`world` in this chapter).

```mermaid
flowchart LR
    A[client buffer] -->|write frame| B[TCP stream]
    B -->|arbitrary chunks| C[server read_full]
    C --> D[length + payload]
    D --> E[process]
    E --> F[write frame]
    F --> A
```

## The two functions that matter

- `read_full`: loop until exactly `n` bytes arrive. A short read is normal.
- `write_all`: loop until every byte is written. `Write::write_all` does this
  for us.

Both distinguish EOF (`Ok(0)`) from a real error (`Err`). `Interrupted` is
retried because a signal can interrupt a blocking syscall.

## Run

```bash
cargo run -p ch04_protocol --bin ch04_server
# another terminal
cargo run -p ch04_protocol --bin ch04_client
```

Expected server output:

```text
listening on 0.0.0.0:1234
client says: hello1
client says: hello2
EOF
```

## Tests

```bash
cargo test -p ch04_protocol
```

Covers round-trip framing, empty payloads, oversized lengths, and EOF in the
middle of a header.

## Rust notes

- The blocking client can use `read_full`; the event loop in chapter 06 cannot,
  because it must never block. It buffers instead.
- `MAX_MSG` is 4 KiB here. Later chapters raise it to 32 MiB for the pipeline
  and large-message tests.
- This is not Redis RESP. See [docs/protocol.md](../docs/protocol.md).
