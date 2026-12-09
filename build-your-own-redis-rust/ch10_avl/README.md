# 10 — Balanced Binary Tree (AVL)

Original chapter: <https://build-your-own.org/redis/10_avltree.html>

## What this crate adds

An arena-based AVL tree with:

- parent pointers;
- subtree height;
- subtree size (`cnt`), which makes it an **order-statistic tree**;
- `rank(node)` and `offset(node, d)` in O(log N);
- generic node access through the `AvlNodeAccess` trait.

This chapter has no server binary; it is a library with a randomized test
suite. Chapter 11 embeds the same `avl.rs` in the sorted set.

```mermaid
flowchart TD
    A[insert leaf] --> B[update height and cnt]
    B --> C{left height = right + 2?}
    C -->|yes| D[fix_left]
    C -->|no| E{right height = left + 2?}
    E -->|yes| F[fix_right]
    E -->|no| G[attach to parent]
    D --> G
    F --> G
    G --> H{parent?}
    H -->|yes| B
    H -->|no| I[return new root]
```

## Rank and offset

For a node `n`:

- rank difference to the left child = `cnt(left child) + 1`;
- rank difference to the right child = `cnt(right child) + 1`;
- when walking up, the difference has the opposite sign.

`offset` uses these differences to walk to the lowest common ancestor and then
down to the target. It does not step through every intermediate node, so
offsetting by 1,000,000 costs the same as offsetting by 1.

```mermaid
flowchart LR
    S[start] --> U{target in right subtree?}
    U -->|yes| R[go right, add left cnt + 1]
    U -->|no| L{target in left subtree?}
    L -->|yes| LFT[go left, subtract right cnt + 1]
    L -->|no| P[go parent, adjust sign]
    R --> D{done?}
    LFT --> D
    P --> D
    D -->|no| U
    D -->|yes| Z[target]
```

## Tests

```bash
cargo test -p ch10_avl
```

- sequential insert of 0..100 is balanced and in order;
- every delete position preserves order, heights, counts, balance, and parent
  links;
- 4,000 random insert/delete operations match `BTreeSet`;
- `rank`, `offset`, `successor`, and `predecessor`.

## Rust notes

- `AvlNode` is a plain struct embedded in data. The tree never owns the data.
- `fix_from` returns the new root; the caller stores it in `AvlTree::root`.
- Deleting a two-child node detaches the successor, copies the deleted node's
  links and auxiliary data into it, and reattaches it. The height/count values
  are correct because the rebalancing pass already updated the deleted node.
- The tests assert `lh.abs_diff(rh) <= 1` and recompute `height`/`cnt` from
  children, so a stale auxiliary field cannot hide.
