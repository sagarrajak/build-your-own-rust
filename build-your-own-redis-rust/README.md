# Build Your Own Redis — Rust Edition

A chapter-by-chapter Rust companion to **Build Your Own Redis with C/C++** by
James Smith ([build-your-own.org/redis](https://build-your-own.org/redis/)).

Every chapter is a runnable Cargo crate. The code grows from a blocking echo
server to a single-threaded event-loop Redis-like server with:

- a hand-written progressive hashtable;
- a TLV serialization format;
- an AVL tree with subtree sizes for rank/offset queries;
- a dual-indexed sorted set;
- monotonic idle timers and TTL expiration via a min-heap;
- a worker pool for offloading large destructors.

This is **not** a translation of the book's prose. The chapter notes are
original summaries, and the Rust code is an independent implementation of the
same concepts. See [Copyright](#copyright).

## Quick start

```bash
# final server
cargo run -p ch14_thread_pool --bin ch14_server

# in another terminal: one command
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 set foo bar
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 get foo

# or the scripted demo
cargo run -p ch14_thread_pool --bin ch14_client
```

The server prints its real address, which is useful when binding port `0`:

```text
listening on 0.0.0.0:45678
```

Use `127.0.0.1:45678` to connect.

## Chapter map

| # | Chapter | Code | Notes |
|---|---------|------|-------|
| 01 | Introduction | — | [docs/01_intro.md](docs/01_intro.md) |
| 02 | Socket Programming | — | [docs/02_sockets.md](docs/02_sockets.md) |
| 03 | TCP Server and Client | [`ch03_tcp`](ch03_tcp/README.md) | blocking, one read/write |
| 04 | Request-Response Protocol | [`ch04_protocol`](ch04_protocol/README.md) | length-prefixed framing |
| 05 | Concurrent IO Models | — | [docs/05_concurrent_io.md](docs/05_concurrent_io.md) |
| 06 | Event Loop (Parts 1 & 2) | [`ch06_event_loop`](ch06_event_loop/README.md) | `poll(2)`, pipelining, buffers |
| 07 | Key-Value Server | [`ch07_kv`](ch07_kv/README.md) | get/set/del over the wire |
| 08 | Hashtables (Parts 1 & 2) | [`ch08_hashtable`](ch08_hashtable/README.md) | progressive chaining table |
| 09 | Data Serialization | [`ch09_serialization`](ch09_serialization/README.md) | TLV responses, `keys` |
| 10 | Balanced Binary Tree | [`ch10_avl`](ch10_avl/README.md) | AVL + subtree sizes |
| 11 | Sorted Set | [`ch11_zset`](ch11_zset/README.md) | dual index, `ZQUERY` |
| 12 | Timer and Timeout | [`ch12_timer`](ch12_timer/README.md) | idle-connection list |
| 13 | Cache Expiration with TTL | [`ch13_ttl`](ch13_ttl/README.md) | min-heap TTL |
| 14 | Thread Pool | [`ch14_thread_pool`](ch14_thread_pool/README.md) | async destruction |

Chapters 01, 02, and 05 are conceptual, so they have notes but no crate.
Chapters 06b and 08b are folded into their `ch06` and `ch08` crates.

## What the final server supports

Commands are case-insensitive. Keys and string values are arbitrary bytes.

| Command | Arity | Response |
|---------|-------|----------|
| `PING` | 1 | string `PONG` |
| `GET key` | 2 | string / nil / wrong-type error |
| `SET key value` | 3 | nil (also clears an existing TTL) |
| `DEL key` | 2 | integer 1/0 |
| `UNLINK key` | 2 | integer 1/0, destructor always offloaded |
| `KEYS` | 1 | array of strings |
| `DBSIZE` | 1 | integer |
| `EXPIRE key ttl_ms` | 3 | integer 1/0; `ttl_ms <= 0` deletes |
| `TTL key` | 2 | remaining ms, `-1` no TTL, `-2` missing |
| `PERSIST key` | 2 | integer 1/0 |
| `ZADD key score member` | 4 | integer 1 if new, 0 if updated |
| `ZSCORE key member` | 3 | double / nil |
| `ZREM key member` | 3 | integer 1/0 |
| `ZCARD key` | 2 | integer |
| `ZRANK key member` | 3 | zero-based rank / nil |
| `ZQUERY key score name offset limit` | 6 | flat array of `[member, score, ...]` |

`ZQUERY` returns members whose `(score, name)` is `>=` the query tuple, after
applying the signed offset. This is the book's simplified interface; it is not
the real Redis command set.

## How the Rust port differs from the C book

The goal is the same concepts with safe, idiomatic Rust. The important
adaptations are:

- **Arena indices instead of intrusive pointers.** C embeds `HNode`/`AVLNode`
  links inside data and uses `container_of`. Rust stores nodes in a
  `Vec` arena and links them with `usize` indices. `HashNode` and
  `AvlNodeAccess` traits return the embedded link struct, so one node can be
  indexed by both a hashtable and a tree without copying.
- **`nix::poll` instead of raw `libc`.** The event loop still calls
  `poll(2)` directly, but through a safe wrapper. No `unsafe` is used anywhere.
- **`std::net` instead of raw sockets.** `TcpListener`/`TcpStream`,
  `set_nonblocking`, `WouldBlock`, and `Interrupted` replace manual `fcntl`
  and `errno` handling.
- **`Vec<u8>` + cursor instead of `char *` + `size_t`.** The `Buffer` type
  keeps a start cursor and compacts when the dead prefix grows.
- **`Instant` instead of `clock_gettime(CLOCK_MONOTONIC)`.** Deadlines are
  millisecond offsets from server start.
- **`std::thread` + `Mutex` + `Condvar` instead of `pthread`.** Same
  producer-consumer pattern, same condition-variable loop.
- **Explicit `TCP_NODELAY`.** The first version of the many-key test exposed
  Nagle/delayed-ACK stalls; both server and test client set `TCP_NODELAY`, and
  protocol writes use one buffer instead of two small writes.

There is more detail in [docs/rust-vs-c.md](docs/rust-vs-c.md).

## Repository layout

```text
build-your-own-redis-rust/
├── Cargo.toml                 # workspace
├── ch03_tcp/                  # one crate per code chapter
├── ch04_protocol/
├── ch06_event_loop/
├── ch07_kv/
├── ch08_hashtable/
├── ch09_serialization/
├── ch10_avl/
├── ch11_zset/
├── ch12_timer/
├── ch13_ttl/
├── ch14_thread_pool/
├── docs/
│   ├── 01_intro.md
│   ├── 02_sockets.md
│   ├── 05_concurrent_io.md
│   ├── architecture.md
│   ├── protocol.md
│   ├── rust-vs-c.md
│   └── testing.md
└── rust-toolchain.toml
```

Each chapter crate is a snapshot of the code at that point. Later chapters
copy earlier modules and change them, just like the book's source folders.
This means some duplication is intentional: `ch14` does not depend on `ch13`,
so you can open a single chapter and read the whole thing.

## Build and test

Requires Rust 1.88+ (edition 2024 and let-chains). The checked-in
`rust-toolchain.toml` selects stable and installs `rustfmt` and `clippy`.

```bash
cargo build --workspace
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

The integration tests start the chapter's server on port `0`, read the
`listening on ...` line, connect to the reported port, and kill the child
process on drop. No fixed ports or external services are required.

## Reading order

1. Read the original chapter.
2. Read the matching chapter README here for the Rust-specific adaptation.
3. Run the crate and its tests.
4. Compare with the previous chapter to see the diff.

The final architecture and data-structure invariants are summarized in
[docs/architecture.md](docs/architecture.md). The wire format is documented in
[docs/protocol.md](docs/protocol.md).

## Copyright

The original book, its prose, and its C/C++ source are © James Smith and are
available at <https://build-your-own.org/redis/>. This repository is an
independent Rust companion: it links to the book, summarizes concepts in its
own words, and implements the same exercises. It does not reproduce the book's
text. If you find the book useful, support the author by buying a copy.
