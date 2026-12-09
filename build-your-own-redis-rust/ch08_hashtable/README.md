# 08 — Hashtables

Original chapters:
[Part 1](https://build-your-own.org/redis/08_hashtables.html) ·
[Part 2](https://build-your-own.org/redis/08b_hashtables_impl.html)

## What this crate adds

`std::HashMap` is replaced by a chaining hashtable with **progressive
rehashing**:

- `HashLink { hcode, next }` lives inside each node;
- the table owns only the bucket arrays;
- nodes live in a caller-owned `Vec<Entry>` arena;
- `newer` receives inserts, `older` is drained 128 nodes at a time;
- a delete can unlink by id, without a second key comparison.

```mermaid
flowchart TD
    A[insert node] --> B[push into newer bucket]
    B --> C{older empty and load at least 8?}
    C -->|yes| D[older = newer]
    D --> E[newer = 2x buckets]
    C -->|no| F[help rehash]
    E --> F
    F --> G[move up to 128 nodes]
    G --> H{older empty?}
    H -->|yes| I[free old buckets]
    H -->|no| J[remember migrate_pos]
```

## Why progressive rehashing

A normal resize is O(N). With hundreds of millions of keys, that is a latency
spike that can make the server unavailable. Progressive rehashing spreads the
work across later operations. Lookups may consult both tables during the
migration, which is the price for bounded pause time.

## Arena instead of `container_of`

```text
buckets[pos] -> node id -> Entry { key, val, HashLink { hcode, next } }
```

C's intrusive `HNode` is equivalent, but Rust cannot safely recover the
container from a raw pointer. Indices are stable across `Vec` growth and can be
shared with the AVL tree in chapter 11.

## Run / tests

```bash
cargo run -p ch08_hashtable --bin ch08_server
cargo test -p ch08_hashtable
```

The tests include:

- 1,000 inserts across several rehashes;
- artificial collisions (all nodes share one hash);
- delete and slot reuse;
- 5,000 random operations compared with `std::HashMap`;
- 1,500 keys over the real TCP server.

## Rust notes

- `HashNode` exposes `hash_link` / `hash_link_mut`, the safe equivalent of the
  C table's `HNode *`.
- `delete_id` is used by the DB and zset; `delete` is the key-based convenience
  wrapper.
- `foreach` walks both tables, so it works during a migration.
- The table's free-slot handling belongs to the caller (`Db`), not the table.
