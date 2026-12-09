# 11 — Sorted Set

Original chapter: <https://build-your-own.org/redis/11_sortedset.html>

## What this crate adds

A sorted set of `(score, name)` pairs with **two indexes over one node**:

```mermaid
graph LR
    Node[ZNode: score, name, HashLink, AvlNode]
    H[Hashtable by name] -->|usize index| Node
    T[AVL by score, name] -->|usize index| Node
```

- Point lookup by name is a hashtable lookup.
- Ordered iteration, seek, rank, and offset are AVL operations.
- Updating a score detaches and reinserts only the AVL link; the hashtable link
  is unchanged.
- Equal scores are ordered by member bytes, so `(score, name)` is a total
  order.

## Commands

| Command | Description |
|---------|-------------|
| `ZADD key score member` | add or update |
| `ZSCORE key member` | score or nil |
| `ZREM key member` | delete |
| `ZCARD key` | number of members |
| `ZRANK key member` | zero-based rank |
| `ZQUERY key score name offset limit` | range from `(score, name)` |

`ZQUERY` is the book's simplified interface: it seeks to the first pair `>=`
the query tuple, applies a signed offset, then returns up to `limit` pairs as
a flat `[member, score, ...]` array.

```mermaid
flowchart LR
    A[seek to first pair at or after score,name] --> B{found?}
    B -->|no| C[empty array]
    B -->|yes| D[apply offset]
    D --> E{node and count below limit?}
    E -->|yes| F[append name + score]
    F --> G[offset +1]
    G --> E
    E -->|no| H[return array]
```

## Run

```bash
cargo run -p ch11_zset --bin ch11_server
cargo run -p ch11_zset --bin ch11_client
```

The scripted client adds three members, queries them, and prints their rank
and score.

## Tests

```bash
cargo test -p ch11_zset
```

- score updates move members;
- equal scores sort by name;
- `ZQUERY` offset/limit;
- 1,000 random operations match a sorted vector;
- wrong-type errors;
- 500 members over TCP survive rehashing and AVL rebalancing.

## Rust notes

- `ZSet` owns `Vec<ZNode>`; both `HMap` and `AvlTree` store indices into it.
  This is the safe version of the book's intrusive multi-index node.
- `ZSet::insert` returns `true` for a new member and `false` for an update.
- `ZRANK` is implemented even though the book leaves it as an exercise; the
  subtree-size augmentation makes it a short loop.
- Scores reject NaN but allow `-inf`/`inf`, matching Redis's ability to use
  infinite scores.
