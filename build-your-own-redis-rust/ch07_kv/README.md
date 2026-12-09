# 07 — Key-Value Server

Original chapter: <https://build-your-own.org/redis/07_basic_server.html>

## What this crate adds

The echo payload becomes a command list:

```text
nstr | len + bytes | len + bytes | ...
```

The server understands `GET`, `SET`, and `DEL`. The value store is a
`std::collections::HashMap` placeholder; chapter 08 replaces it.

The response is still the simple status/data format from this chapter:

```text
status: u32 | data
```

`RES_OK = 0`, `RES_NX = 1`, `RES_ERR = 2`. Chapter 09 replaces this with TLV.

```mermaid
flowchart LR
    A[frame payload] --> B[parse nstr + args]
    B --> C{command}
    C -->|get| D[HashMap lookup]
    C -->|set| E[HashMap insert]
    C -->|del| F[HashMap remove]
    D --> G[status + data]
    E --> G
    F --> G
    G --> H[frame response]
```

## Run

```bash
cargo run -p ch07_kv --bin ch07_server
cargo run -p ch07_kv --bin ch07_client -- 127.0.0.1:1234 set foo bar
cargo run -p ch07_kv --bin ch07_client -- 127.0.0.1:1234 get foo
cargo run -p ch07_kv --bin ch07_client -- 127.0.0.1:1234 del foo
```

## Tests

```bash
cargo test -p ch07_kv
```

- `GET`/`SET`/`DEL` over TCP;
- unknown command returns `RES_ERR` and keeps the connection open;
- binary keys and values;
- pipelined commands answered in order;
- parser rejects trailing garbage and too many arguments.

## Rust notes

- `Vec<Vec<u8>>` represents the command list. Keys and values are bytes, not
  `String`; commands are compared with `eq_ignore_ascii_case`.
- `Cursor` in `request.rs` centralizes bounds checks and returns a small
  `ProtocolError` instead of panicking.
- The parser enforces `MAX_ARGS = 1024` and `MAX_MSG = 32 MiB` before
  allocating.
- A malformed argument list closes the connection; an unknown command is a
  normal error response.
