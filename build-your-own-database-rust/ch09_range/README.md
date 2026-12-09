# 09 — Range query

Original chapter: <https://build-your-own.org/database/09_range.html>

## What this crate adds

- `Cursor`, a path from the root to one leaf position.
- `Seek` with `GE`, `GT`, `LE`, and `LT`.
- Forward and backward iteration across leaf boundaries.
- `Database::scan` for primary-key ranges.
- The order-preserving encoding is now exercised end to end.

```mermaid
flowchart TD
    A[seek key + cmp] --> B[walk internal nodes]
    B --> C[leaf position]
    C --> D{cmp already satisfied?}
    D -->|no| E[next or prev]
    D -->|yes| F[valid cursor]
    F --> G[key/val]
    G --> H[next/prev]
    H --> I{crossed a leaf?}
    I -->|yes| J[move path to sibling and descend]
    I -->|no| G
```

A cursor owns `Arc<Page>` frames. That means moving it can load or reuse pages
without borrowing the pager for the lifetime of the iterator.

## Run and test

```bash
cargo test -p ch09_range
```

`tests/cursor.rs` checks all four seek operators before the first key, after the
last key, and in the middle, plus 200-key forward and backward traversals.
`tests/scan.rs` checks full scans, closed and open ranges, reverse scans, empty
results, deletes, and reopen.

## Rust notes

- The empty key is the tree's internal sentinel. Cursors skip it so callers
  never see it.
- `Cursor::key` returns a borrowed slice into the leaf `Arc`; `val` does the
  same. There is no per-step allocation.
- A reverse range is just `Cmp::Le` for the start and `Cmp::Ge` for the end; the
  scanner chooses `prev` based on the start comparison.
