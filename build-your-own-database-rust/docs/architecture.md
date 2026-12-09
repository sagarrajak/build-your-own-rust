# Architecture

## Layers

```mermaid
graph TD
    SQL["ch13-ch14<br/>parser, AST, evaluator, REPL"]
    REL["ch08-ch10<br/>tables, records, indexes, scans"]
    TX["ch11-ch12<br/>transactions, shared DB"]
    KV["ch06-ch07<br/>KV root, meta page, free list"]
    BT["ch04-ch05<br/>B+tree algorithms"]
    NODE["node encode/decode<br/>NodeRef, NodeBuilder"]
    PAGER["pager<br/>PageIo, PageCache, pending writes"]
    FILE["FileBackend<br/>RealFile | MemFile"]

    SQL --> REL --> TX --> KV
    KV --> BT --> NODE
    KV --> PAGER
    BT -. "PageManager" .-> PAGER
    PAGER --> FILE
```

The B+tree is intentionally unaware of files. It only sees a `PageManager`:

```rust
pub trait PageManager {
    fn get(&self, id: PageId) -> Result<Arc<Page>>;
    fn alloc(&mut self, page: Page) -> Result<PageId>;
    fn free(&mut self, id: PageId) -> Result<()>;
}
```

`MemPager` implements it for chapters 4-5. `Pager` implements it for the
durable chapters, adding a free list and a per-update fence.

## Commit path

```mermaid
sequenceDiagram
    participant T as B+tree
    participant P as Pager
    participant F as FileBackend
    T->>P: alloc(new page) / free(old page)
    P->>P: stage pending pages, update free list
    T-->>P: new root
    P->>F: write all pending pages
    P->>F: fsync (phase 1 barrier)
    P->>F: write meta page (root, page count, free-list state)
    P->>F: fsync (commit point)
    P->>P: merge pending into cache
```

A failure before the second fsync leaves the old root reachable. A failure
during or after the meta write is recorded with a `failed` flag, and the next
commit rewrites the known meta state before doing more work.

## Table layout

Every table gets a 32-bit prefix. A row is split into:

- **key**: table prefix + encoded primary-key columns;
- **value**: encoded non-primary-key columns.

A secondary index is another key range:

- **key**: index prefix + index columns + primary-key columns;
- **value**: empty.

The primary key is appended so every index entry is unique and can point back
to exactly one row.

## Transactions

`DbTx` snapshots the tree root and the free-list state. All writes go into the
same pending page set. `commit` runs the two-phase update once for the whole
transaction; `abort` restores the snapshot and discards pending pages. A
multi-key update (row plus several index entries) therefore becomes atomic.
