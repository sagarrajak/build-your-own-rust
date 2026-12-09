# 01 — Introduction

Original chapter: <https://build-your-own.org/redis/01_intro_redis.html>

## What Redis is

Redis is an in-memory key-value server. The simplest mental model is a
`map<string, string>` reachable over a network, but Redis values can also be
hashes, lists, and sorted sets. That extra structure is why it is often called
a *data structure server*: the server, not the client, owns the indexes and
the algorithms that make range and rank queries fast.

## Why build one from scratch

Using a library teaches the API; building the library teaches the constraints.
A small Redis clone touches three skills that are hard to learn from CRUD work:

1. **Network programming** — byte streams, framing, readiness, concurrency.
2. **Data structures** — hashtables, balanced trees, heaps, and the tradeoffs
   that only appear at scale.
3. **Low-level reasoning** — memory layout, endianness, syscalls, and
   worst-case latency.

The original book uses C/C++ because those constraints are visible. This Rust
port keeps the constraints but uses safe abstractions where they do not hide
the lesson.

## What this Rust port keeps

- The same incremental milestones: echo server → framing → event loop → KV →
  hashtable → serialization → AVL → sorted set → timers → TTL → thread pool.
- The same wire protocol (not real Redis RESP).
- The same data-structure behavior: progressive rehashing, AVL rotations,
  subtree sizes, min-heap TTLs, bounded timer work per loop iteration.
- The same emphasis on worst-case latency, not just average throughput.

## What it changes

- Intrusive C pointers become arena indices; `container_of` becomes a trait
  that exposes the embedded link node.
- `errno` and negative return codes become `io::Result` and `ErrorKind`.
- `poll(2)` is called through `nix`, with no `unsafe`.
- `pthread` becomes `std::thread`, `Mutex`, and `Condvar`.
- The C `char name[0]` flexible array becomes a `Vec<u8>`. This costs one
  allocation per sorted-set node, but keeps ownership obvious. A production
  port could revisit that tradeoff.

The chapter notes focus on the Rust adaptation. Read the original chapter for
the full narrative and the C/C++ code.
