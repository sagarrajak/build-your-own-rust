# 02 — Indexing data structures

The book narrows the problem before choosing a data structure. The target is
OLTP: point queries and small range scans. The two practical on-disk options
are a B+tree and an LSM-tree.

## What the database must support

```mermaid
flowchart LR
    A[Query] --> B{Point or range?}
    B -->|point| C[Seek one key]
    B -->|range| D[Seek start, then iterate]
    C --> E[Ordered index]
    D --> E
    E --> F[B+tree or LSM-tree]
```

A hash table is enough for point queries but cannot iterate a sorted range, so
it is not the storage engine here.

## Why pages

Disk and CPU-cache IO happen in blocks, not bytes. The database chooses a
fixed **page** (4 KiB in this port) and stores one B+tree node per page. Fixed
pages make allocation and reuse simple: every deleted page is interchangeable
with every other deleted page, which is exactly what the free list exploits.

## B+tree vs LSM-tree

- A **B+tree** updates a path from root to leaf. The copy-on-write variant
  writes new nodes instead of modifying old ones, which gives atomic root
  switches and cheap snapshots.
- An **LSM-tree** buffers recent writes and merges sorted runs. It trades
  read amplification for write throughput and needs compaction.

This repository follows the B+tree path because it exposes persistence,
copy-on-write, and page reuse directly. See
[03_btree_ideas.md](03_btree_ideas.md) for the invariants and the crash-recovery
argument.
