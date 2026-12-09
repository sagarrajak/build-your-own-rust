# Testing

## Three layers

1. **Unit tests** for encoders, decoders, key ordering, parser precedence, and
   expression evaluation.
2. **Model tests** that compare the B+tree against `BTreeMap` under random
   inserts, updates, and deletes.
3. **Crash tests** that use `MemFile` to separate volatile writes from durable
   bytes, then reopen from the durable state.

## Invariant checker

Every B+tree chapter exposes `inspect`, which walks the tree and checks:

- each page fits in `PAGE_SIZE`;
- keys inside a node are strictly sorted;
- an internal parent's separator equals the child's first key;
- every node is reachable exactly once;
- all leaves are at the same depth.

`walk` returns the logical key/value pairs (the empty sentinel is filtered), so
tests can compare against a `BTreeMap` in order.

## Deterministic crash tests

```rust
let file = MemFile::new();
let mut kv = Kv::open_backend(Arc::new(file.clone()))?;
kv.set(b"a", b"old")?;
file.fail_next_write();          // fail phase 1
assert!(kv.set(b"a", b"new").is_err());
assert_eq!(kv.get(b"a")?, Some(b"old".to_vec()));

file.crash();                    // drop the volatile page cache
let kv = Kv::open_backend(Arc::new(file.clone()))?;
assert_eq!(kv.get(b"a")?, Some(b"old".to_vec()));
```

The injected failures cover:

- data page write failure;
- data `fsync` failure;
- meta page write failure after the data was synced;
- meta `fsync` failure;
- reopening after each of those states.

The tests also cover the `failed` flag, which rewrites the last known meta page
before the next commit.

## Concurrency tests

`ch12_concurrency` starts several reader threads and one writer. Readers verify
that every observed value is either the old value or the new value, never a
missing or partial row. A second test reads two rows inside one read closure
while a writer updates both rows in one transaction and checks that the
snapshot never mixes versions.

The versioned free list has a direct unit test: pages tagged with version 2
cannot be popped while `min_reader` is 1, but become available when it advances
to 2.

## SQL tests

`ch14_sql` has end-to-end tests for:

- `CREATE TABLE` with primary keys and indexes;
- multi-row `INSERT`, `REPLACE`, and `UPSERT`;
- `SELECT *`, expressions, aliases, filters, `INDEX BY`, and `LIMIT`;
- `UPDATE` and `DELETE` with filters;
- error paths (unknown table/column, wrong type, division by zero, bad index);
- reopening the database from the same backing file;
- a pipe-driven smoke test of the `byodb` REPL binary.

## Commands

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```
