# 04 — B+tree node and insertion

Original chapter: <https://build-your-own.org/database/04_btree_code_1.html>

## What this crate adds

- The 4 KiB node format: header, child pointers, offsets, and key/value data.
- `NodeRef<'a>`, a zero-copy, validated view over one node.
- `NodeBuilder`, which writes a node with a known final key count.
- `BTree::get` and `BTree::insert` with copy-on-write splits.
- `PageManager`, the trait that isolates the tree from memory vs disk.
- `MemPager`, an in-memory page source for tests.

```mermaid
flowchart TD
    A[insert key] --> B[find leaf]
    B --> C{copy-on-write leaf}
    C --> D{fits one page?}
    D -->|yes| E[alloc page, return]
    D -->|no| F[split into 2 or 3 pages]
    F --> G[alloc pages]
    G --> H[replace one pointer with several]
    H --> I{parent fits?}
    I -->|no| F
    I -->|yes| J[new root if the old root split]
```

The tree stores a sentinel empty key in the root so `search_le` always has a
position. `BTree::walk` filters that sentinel out.

## Run and test

```bash
cargo test -p ch04_btree
```

Tests cover node round-trips, corrupt offsets, ordered inserts, reverse-order
inserts, maximum-size keys and values, root splits, and an invariant checker
(`BTree::inspect`).

## Rust notes

- `NodeRef` borrows the page; keys and values are returned as `&[u8]` without
  allocation.
- The builder allocates a two-page scratch buffer because an inserted node may
  temporarily exceed one page before splitting.
- `PageId(0)` means “no root”. `MemPager` starts allocating at page 1 so this
  stays true.
