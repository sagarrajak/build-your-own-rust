# 10 — Secondary indexes

Original chapter: <https://build-your-own.org/database/10_secondary_index.html>

## What this crate adds

- Index definitions on `TableDef`, including a prefix allocation per index.
- Primary-key columns are appended to every index, making each entry unique.
- Index maintenance on insert, update, and delete.
- Index selection for range scans.
- Partial-key encoding for index-prefix queries.

```mermaid
flowchart TD
    A[range columns] --> B{prefix of primary key?}
    B -->|yes| C[scan the primary key]
    B -->|no| D{prefix of an index?}
    D -->|no| E[error: no index]
    D -->|yes| F[choose the shortest matching index]
    F --> G[encode range with missing columns as max]
    G --> H[scan index keys]
    H --> I[extract PK from index key]
    I --> J[fetch the full row]
```

The “max” encoding is `0xff` for a string (no real encoding starts with
`0xff`) and eight `0xff` bytes for an `int64`.

## Run and test

```bash
cargo test -p ch10_secondary
```

Tests cover point and range index scans, updates that move a row between index
entries, deletes that remove index entries, multi-column prefixes, covering
indexes, and errors for columns that no index covers.

## Rust notes

- `check_index_keys` appends the primary key before the definition is stored.
- Index maintenance uses the same `stage_update`/`stage_delete` calls as normal
  rows. This is what makes the whole row-plus-index update atomic in chapter 11.
- An index scan deliberately re-fetches the row instead of decoding all
  columns from the index key; covering indexes could skip that step later.
