# 11 — Atomic transactions

Original chapter: <https://build-your-own.org/database/11_transactions.html>

## What this crate adds

- `Kv::begin`, `commit`, and `abort`.
- `Snapshot`: the tree root, free-list state, and failure flag.
- `stage_set`, `stage_update`, and `stage_delete`, which modify the tree but do
  not write to disk.
- `DbTx`, a database-level transaction with `create_table`, `get`, `scan`,
  `insert`, `update`, `upsert`, and `delete`.
- Automatic abort on `Drop` if the transaction was neither committed nor
  explicitly aborted.

```mermaid
sequenceDiagram
    participant C as caller
    participant T as DbTx
    participant K as Kv
    participant F as file
    C->>T: begin()
    T->>K: snapshot root + free list
    C->>T: update row and indexes
    T->>K: stage pages only
    alt commit
        C->>T: commit()
        T->>K: write pending pages
        T->>F: fsync
        T->>F: write meta
        T->>F: fsync
    else abort
        C->>T: abort()
        T->>K: restore snapshot, drop pending pages
    end
```

The important property is that a row update plus its secondary-index updates
are either all visible or all gone.

## Run and test

```bash
cargo test -p ch11_transactions
```

Tests cover commit, abort, read-your-own-writes, table creation inside a
transaction, indexed updates rolling back, dropping an uncommitted transaction,
a failed write during commit, and many rows committing together.

## Rust notes

- `DbTx` holds `&mut Database` plus a `KvSnapshot`.
- `DbTx::commit` consumes `self`; a transaction cannot be committed twice.
- A phase-1 commit error aborts through the snapshot. A phase-2 meta error sets
  the KV's `failed` flag and leaves the in-memory state for the next commit to
  reconcile.
- `Database::create_table`, `insert`, `update`, and `delete` internally use the
  same transaction path, so the non-transactional API is not a separate code
  path.
