# 03 — B+tree ideas and crash recovery

## Invariants

A B+tree keeps three invariants:

1. every leaf is at the same depth;
2. every node fits in one page;
3. no non-root node is empty.

Insertion restores the first two by splitting an oversized node and propagating
the split to its parent. Deletion restores the third by merging a sparse node
with a sibling.

```mermaid
flowchart TD
    A[Insert key] --> B[Find leaf]
    B --> C[Copy leaf and add key]
    C --> D{Leaf fits?}
    D -->|yes| E[Replace link]
    D -->|no| F[Split into 2 or 3 pages]
    F --> G[Replace one link with several]
    G --> H{Parent fits?}
    H -->|no| F
    H -->|yes| I[New root if needed]
```

## Copy-on-write

An update never modifies a live page. It copies the leaf, copies every parent
on the path, and finally switches the root pointer. Nodes not on the path are
shared with the old version.

```text
      d            d          D*
     / \          / \        / \
    b   e   =>   b   e  +  B*  e
   / \          / \        / \
  a   c        a   c      a   C*
```

This is why the tree is also called *immutable* or *persistent*. It gives
snapshot isolation for free and makes crash recovery a single pointer update.

## Making the root durable

The root pointer lives in page 0, the **meta page**. A commit is two phases:

1. write all new pages and `fsync` them;
2. write the meta page (new root) and `fsync` it.

If the process crashes between the phases, the old meta page still points at
the old tree. The new pages are unreferenced but harmless. This is implemented
in [`ch06_kv`](../ch06_kv/README.md).

## The alternative: double-write

Instead of preserving the old version, a database can save the new pages,
fsync them, then update the tree in place. Recovery blindly reapplies the saved
pages. The saved copies need checksums because a torn copy must be ignored.
This port uses copy-on-write because it is simpler and makes snapshots cheap.
