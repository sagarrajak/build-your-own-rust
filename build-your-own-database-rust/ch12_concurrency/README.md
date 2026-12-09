# 12 — Concurrent readers and writer

Original chapter: <https://build-your-own.org/database/12_concurrency.html>

## What this crate adds

- `SharedDb`, an `RwLock<Database>` wrapper:
  - `read(|db| ...)` allows many concurrent readers;
  - `write(|db| ...)` serializes one writer and excludes readers.
- A `versioned free list` with `min_reader` gating, already present in the
  lower layers, plus a direct test that newer pages are not reused while an
  older reader exists.
- End-to-end tests with four reader threads, one writer thread, and transaction
  updates.

```mermaid
flowchart LR
    R1[reader] --> L{RwLock}
    R2[reader] --> L
    R3[reader] --> L
    W[writer] --> L
    L -->|read guard| D[(Database)]
    L -->|exclusive write guard| D
    D --> COW[copy-on-write pages]
    COW --> FL[versioned free list]
```

## The trade-off

The book's final design lets readers keep using a snapshot while a writer
commits. That requires a page lease mechanism: a page freed by the writer
cannot be reused until every reader older than that version is gone.

This port implements the same versioned free list and tests its fence, but the
public `SharedDb` uses `RwLock` for simplicity. The guarantees it provides are:

- readers never observe a half-applied transaction;
- multiple readers run concurrently;
- one writer is serialized;
- a read closure sees a single consistent database state.

The stronger “reader during writer commit” guarantee is a possible extension:
share the `FileBackend` and page cache, give each reader a root/version
snapshot, and set the writer's `min_reader` from the reader registry.

## Run and test

```bash
cargo test -p ch12_concurrency
```

`tests/concurrency.rs` checks that readers never see a partial value, that a
read closure reading two rows sees one version, that an aborted write closure
leaves no rows, that `SharedDb` is `Send + Sync`, and that version 2 pages are
not popped while `min_reader` is 1.

## Rust notes

- `RwLock` poisoning is mapped to `Error::LockPoisoned` instead of panicking.
- `Database` read methods take `&self`, which is what makes concurrent read
  guards possible. The table cache was removed for this reason.
- Writers can still use `DbTx` inside a write closure; the whole transaction is
  inside the exclusive guard.
