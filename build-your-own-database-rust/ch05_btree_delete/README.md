# 05 — B+tree deletion and testing

Original chapter: <https://build-your-own.org/database/05_btree_code_2.html>

## What this crate adds

- `BTree::delete`.
- Leaf deletion and node merging.
- A merge threshold of a quarter page, so sparse trees do not grow forever.
- Root collapse when the tree becomes empty.
- Random-operation model tests against `BTreeMap`.

```mermaid
flowchart TD
    A[delete key] --> B[find leaf]
    B --> C{found?}
    C -->|no| D[return false]
    C -->|yes| E[copy leaf without key]
    E --> F{leaf sparse?}
    F -->|no| G[replace link]
    F -->|yes| H{sibling fits?}
    H -->|yes| I[merge, replace two links with one]
    H -->|no| J[propagate empty node]
    J --> K{parent empty?}
    K -->|yes| F
    K -->|no| G
```

A parent key always equals the first key of its child. The invariant checker
in `inspect` verifies that after every operation, in addition to page size,
sorted keys, and equal leaf depth.

## Run and test

```bash
cargo test -p ch05_btree_delete
```

## Rust notes

- `tree_delete` returns `Option<Vec<u8>>`: `None` means “not found”, which
  avoids freeing pages on a failed lookup.
- Merged nodes are built with the **child's** node type. Using the parent's
  type here was the one real bug found by the invariant checker during the
  port.
- Deletion never splits, so the encoded replacement always fits a page.
