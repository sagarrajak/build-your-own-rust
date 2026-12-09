# 13 — Cache Expiration with TTL

Original chapter: <https://build-your-own.org/redis/13_heap.html>

## What this crate adds

TTL support backed by an array-encoded minimum heap:

- `EXPIRE key ttl_ms` adds or updates a deadline;
- `TTL key` returns remaining milliseconds, `-1` for no deadline, `-2` for a
  missing key;
- `PERSIST key` removes a deadline;
- `SET` clears an existing TTL;
- `DEL`/`UNLINK` remove the heap entry;
- `Db::process_timers` deletes at most 2,000 expired keys per loop iteration.

```mermaid
flowchart TD
    A[EXPIRE key ms] --> B{ms at most 0?}
    B -->|yes| C[delete key now]
    B -->|no| D[heap.upsert entry, now + ms]
    D --> E[deadline in heap]
    E --> F[event loop poll timeout]
    F --> G[process_timers now]
    G --> H{heap min before now?}
    H -->|yes| I[remove key + heap entry]
    I --> J{2000 keys done?}
    J -->|no| H
    J -->|yes| K[next poll timeout 0]
    H -->|no| L[normal poll]
```

## Why a min-heap

A TTL is an arbitrary timestamp. The only query is "what is the earliest
deadline?", repeated as deadlines expire. A min-heap gives O(1) peek and
O(log N) insert/update/remove, with no pointers or per-node allocation.

The array layout is the implicit binary tree:

```text
parent(i) = (i + 1) / 2 - 1
left(i)   = 2 * i + 1
right(i)  = 2 * i + 2
```

`positions[entry_id]` stores the current heap slot, so a TTL can be updated or
removed without scanning the heap.

## Bounded work

If 100,000 keys expire at once, deleting them all would stall the event loop.
The 2,000-key cap leaves the rest in the heap. `next_timer_ms` sees the still
expired minimum, returns 0, and the next `poll` returns immediately. IO
readiness is still processed between batches.

## Run

```bash
cargo run -p ch13_ttl --bin ch13_server
cargo run -p ch13_ttl --bin ch13_client -- 127.0.0.1:1234 set foo bar
cargo run -p ch13_ttl --bin ch13_client -- 127.0.0.1:1234 expire foo 1000
cargo run -p ch13_ttl --bin ch13_client -- 127.0.0.1:1234 ttl foo
```

## Tests

```bash
cargo test -p ch13_ttl
```

- `EXPIRE`/`TTL`/`PERSIST` over TCP;
- `SET` clears the TTL;
- `EXPIRE 0` deletes immediately;
- expired key disappears and `DBSIZE` reaches zero;
- deleting a key removes its heap entry;
- 2,500 keys expire without starving the loop.

## Rust notes

- `Process_timers` compares `expire_at_ms < now`; a deadline exactly equal to
  now is processed on the next millisecond.
- The heap owns the `entry_id -> position` map. The book stores the index in
  the entry; the separate map is the safe Rust equivalent.
- `SET` calls `heap.remove(id)` before replacing the value, so an old deadline
  cannot delete the new value later.
