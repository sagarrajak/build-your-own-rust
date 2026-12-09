# 06 — Persist to disk

Original chapter: <https://build-your-own.org/database/06_btree_disk.html>

## What this crate adds

- `FileBackend` with a real file implementation and a deterministic in-memory
  implementation.
- `PageIo`: pending pages, a bounded `PageCache`, and positioned reads/writes.
- The meta page: signature, root pointer, and page count.
- Two-phase commit: data pages + `fsync`, meta page + `fsync`.
- Rollback after a failed data write or sync.
- The `failed` flag for an uncertain meta write/sync.

```mermaid
sequenceDiagram
    participant KV as Kv
    participant IO as PageIo
    participant F as FileBackend
    KV->>IO: append new pages
    IO->>F: write each page
    IO->>F: fsync
    IO->>F: write meta (root, page_used)
    IO->>F: fsync
    IO->>IO: merge pending into cache
```

There is no free list yet: old pages are simply abandoned. Reusing them is
chapter 7.

## Run and test

```bash
cargo test -p ch06_kv
```

The tests inject failures at each write/sync point and reopen from the durable
bytes. They also verify that a failed update leaves the old value readable.

## Rust notes

- `FileBackend` methods take `&self`; `RealFile` uses `read_exact_at`/
  `write_all_at`, so readers and writers do not need a file cursor.
- `MemFile` keeps `volatile` and `durable` byte vectors. `sync` copies one to
  the other; `crash` throws the volatile copy away.
- The cache holds `Arc<Page>`, so evicting an entry cannot invalidate a page a
  caller still holds.
