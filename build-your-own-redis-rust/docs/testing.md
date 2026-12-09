# Testing

Run everything:

```bash
cargo test --workspace
```

Run one chapter:

```bash
cargo test -p ch11_zset
cargo test -p ch13_ttl --test ttl
```

## Test layers

| Layer | What it covers | Where |
|-------|----------------|-------|
| Unit | buffer, framing, request parsing, TLV, hashtable, AVL, heap, thread pool | `#[cfg(test)]` modules |
| Data-structure stress | random operations vs `HashMap`, `BTreeSet`, sorted vectors, minimum search | unit modules |
| Integration | real TCP server, real event loop, real timers | `tests/*.rs` |
| Timing | idle timeout, TTL expiration, mass expiration | `ch12`, `ch13` integration tests |

## The server harness

Every integration test follows the same pattern:

1. Spawn `env!("CARGO_BIN_EXE_server")` with `--port 0`.
2. Read the first stdout line: `listening on 0.0.0.0:PORT`.
3. Connect to `127.0.0.1:PORT`.
4. Set `TCP_NODELAY`.
5. Kill and wait for the child in `Drop`.

Port `0` lets the OS choose a free port, so tests can run in parallel and do
not collide with a developer's running server.

```mermaid
sequenceDiagram
    participant T as Test
    participant S as Server process
    participant K as Kernel
    T->>S: spawn --port 0
    S->>K: bind 0.0.0.0:0
    K-->>S: assigned port
    S-->>T: "listening on 0.0.0.0:PORT"
    T->>K: connect 127.0.0.1:PORT
    T->>S: framed requests
    S-->>T: framed responses
    T->>S: kill + wait
```

## What the tests prove

### Chapter 04

- Round-trip framing.
- Oversized length rejection.
- EOF in the middle of a header.

### Chapter 06

- Echo of one request.
- Three requests written in one buffer are parsed and answered in order.
- A 1 MiB message spans many reads and writes.

### Chapter 07

- `GET`/`SET`/`DEL` over the wire.
- Unknown command keeps the connection alive.
- Binary keys and values.
- Pipelined requests.

### Chapter 08

- 1,500 keys survive multiple rehashes.
- Lookup, delete, and free-slot reuse.
- Artificial collisions.
- 5,000 random operations match `HashMap`.

### Chapter 09

- Every TLV type round-trips.
- Double bits are preserved exactly.
- Truncation, trailing bytes, unknown tags, and huge array counts are rejected.
- `KEYS` and `DBSIZE`.

### Chapter 10

- In-order insertion produces a balanced tree.
- Every delete position preserves invariants.
- 4,000 random insert/delete operations match `BTreeSet`.
- `rank`, `offset`, `successor`, and `predecessor`.

### Chapter 11

- Score updates move members.
- Equal scores are ordered by name.
- `ZQUERY` offset/limit.
- 1,000 random zset operations match a sorted vector.
- Wrong-type errors.
- 500 members survive rehashing and AVL rebalancing.

### Chapter 12

- An idle connection is closed after the configured timeout.
- Activity keeps a connection alive.
- Closing idle connections does not break new ones.

### Chapter 13

- `EXPIRE`/`TTL`/`PERSIST`.
- `SET` clears a TTL.
- `EXPIRE 0` deletes immediately.
- Deleting a key removes its heap entry.
- 2,500 keys expire without starving the event loop.

### Chapter 14

- 100 pool jobs all run; shutdown joins workers.
- `UNLINK` on a 1,500-member zset leaves the server responsive.
- `DEL` on a 1,200-member zset works.
- Every command family still works together.

## Manual smoke test

```bash
cargo run -p ch14_thread_pool --bin ch14_server -- --port 1234
```

In another terminal:

```bash
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 set foo bar
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 get foo
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 zadd board 10 alice
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 zadd board 20 bob
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 zquery board 0 "" 0 10
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 expire foo 500
cargo run -p ch14_thread_pool --bin ch14_client -- 127.0.0.1:1234 ttl foo
```

The client prints the decoded `Value`, e.g. `bar`, `(nil)`, `[alice, 10, bob, 20]`.

## Formatting and lints

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

The code intentionally avoids `unsafe`; clippy is part of the quality gate.
