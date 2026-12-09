# 07 — Free list

Original chapter: <https://build-your-own.org/database/07_free_list.html>

## What this crate adds

- A durable free list stored in ordinary pages.
- `Pager`, which replaces append-only allocation with reuse.
- `max_seq`: a one-update fence so pages freed by the current update are not
  immediately reused.
- Meta-page fields for the list head, tail, and sequence numbers.

Each free-list node holds `next` plus `(page, version)` pairs. Items are pushed
at the tail and popped at the head, so the list is FIFO and ordered by version.

```mermaid
flowchart LR
    H[head] --> N1[node] --> N2[node] --> T[tail]
    N1 --> P1[page 10]
    N1 --> P2[page 11]
    T --> P3[page 12]
```

When a head node is drained it is itself pushed back as a free page. New tail
nodes are appended only when the current tail is full.

## Run and test

```bash
cargo run -p ch07_freelist --bin kv -- /tmp/byodb.kv set hello world
cargo run -p ch07_freelist --bin kv -- /tmp/byodb.kv get hello
cargo test -p ch07_freelist
```

`pages_are_reused_after_delete` inserts 500 rows, deletes them, inserts 500
fresh rows, and asserts the file did not grow by 16+ pages. A random workload
also checks the KV against `BTreeMap` before and after reopening.

## Rust notes

- The free list's fields are part of the meta snapshot; rollback restores the
  whole `FreeList` value, not just the tree root.
- Emptying the last node is a special case: the list keeps at least one node so
  `head` and `tail` never become zero.
- `PageIo::update_page` copies a page, applies a closure, and stages it. This
  is cheap for the few bytes a free-list node changes and keeps the cache
  immutable.
