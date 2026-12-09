# 12 — Timer and Timeout

Original chapter: <https://build-your-own.org/redis/12_timer.html>

## What this crate adds

Idle-connection timeouts:

- a monotonic `Clock` based on `Instant`;
- a doubly linked list of connections ordered by last activity;
- `last_active_ms`, `idle_prev`, `idle_next` on each `Conn`;
- `poll` timeout computed from the head of the list;
- expired connections are closed and removed after each wakeup.

```mermaid
flowchart TD
    A[connection accepts or does IO] --> B[update last_active_ms]
    B --> C[move to list back]
    C --> D[nearest timer = head + timeout]
    D --> E[poll with timeout]
    E --> F[poll returned]
    F --> G[process idle timers]
    G --> H{head expired?}
    H -->|yes| I[detach, drop conn]
    I --> H
    H -->|no| A
```

## Why a linked list

All connections use the same timeout. Activity moves a connection to the back,
so the front is always the next one to expire. Detaching an arbitrary node and
pushing to the back are O(1) with a doubly linked list. An array/`VecDeque`
would make "remove from the middle" O(N).

The list head/tail are `Option<usize>` indices. A connection's fd is its index
in `conns`, so the links are fd values. When a connection closes, it is
detached before the slot is dropped.

## Run

```bash
cargo run -p ch12_timer --bin ch12_server -- --idle-timeout-ms 5000
```

Connect with `socat` or `nc`, send nothing, and watch the server close the
connection after five seconds:

```bash
socat tcp:127.0.0.1:1234 -
```

## Tests

```bash
cargo test -p ch12_timer
```

- idle connection is closed;
- activity keeps it alive;
- closing several idle connections does not break new ones.

The tests use 150-300 ms timeouts and generous sleeps; they are timing-based,
so they are the most environment-sensitive tests in the repo.

## Rust notes

- `Instant` is monotonic; wall-clock time is never used for deadlines.
- `PollTimeout::try_from(ms)` is used with a clamp to `i32::MAX`, so a large
  timeout does not overflow.
- The connection is temporarily put back into its `Option` slot while the list
  is unlinked, because the list helpers need to see its `prev`/`next` links.
- `process_idle_timers` runs after every `poll` return, including timeouts.
