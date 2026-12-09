# Memory management

This port replaces the Go book's garbage collector and `mmap` calls with
explicit Rust ownership. The goal is not to mimic `malloc`; it is to make every
page's lifetime visible in the type system.

## Pages are owned values

```rust
pub const PAGE_SIZE: usize = 4096;

pub struct Page([u8; PAGE_SIZE]);
```

`Page` is a single heap allocation and is deliberately not `Copy`. Moving it
moves a pointer-sized value, not 4 KiB of bytes. `Arc<Page>` is the shared,
immutable handle:

```rust
let page: Arc<Page> = pages.get(id)?;
let node = NodeRef::parse(page.as_bytes())?;
let key = node.key(index); // borrows the page, no copy
```

When the cache, a tree walk, and an iterator each hold an `Arc`, eviction from
the cache only drops one reference. The page stays alive until the last reader
is done. There is no GC pause and no finalizer ordering problem.

## Zero-copy reads

`NodeRef<'a>` is a validated view over page bytes:

```rust
pub struct NodeRef<'a> {
    buf: &'a [u8],
}
```

It exposes `kind`, `nkeys`, `ptr`, `key`, `val`, and `search_le` directly over
the encoded layout. No per-key `Vec` is allocated during a lookup or a scan.
The builder is the only place that writes:

```rust
let mut builder = NodeBuilder::new(NodeType::Leaf, old.nkeys() + 1)?;
builder.push_range(&old, 0, pos)?;
builder.push(0, key, val)?;
builder.push_range(&old, pos, old.nkeys() - pos)?;
```

## A bounded page cache

`PageCache` keeps at most a fixed number of pages (256 by default) and evicts
the least recently used one. It stores `Arc<Page>`, so eviction never
invalidates a pointer held by the tree. A cache miss reads exactly one page
with `FileBackend::read_at`; there is no read-ahead heuristic in this toy.

Why not `mmap`? The book uses it for convenience. The Rust port prefers
positioned reads because they:

- keep memory bounded and measurable;
- avoid `SIGBUS` when a file is truncated or a read fails;
- need no `unsafe` and no `mremap`;
- make crash/fault injection a normal `FileBackend` implementation.

## Copy-on-write and reference counting

An update builds a new path and never mutates a page that an older version can
reach. The old version is just an old root plus `Arc`s to its pages. This is
what makes `DbTx` snapshots and read-only scans cheap.

The free list is still necessary: `Arc` only tells us when an in-memory page
can be dropped. It does not tell the database which **file** pages are safe to
overwrite after a restart. The free list is the durable equivalent of the
reference count.

## Deterministic teardown

There is no background collector. When a transaction aborts, pending pages are
dropped immediately. When a page's last `Arc` goes away, its allocation is
released. The only long-lived memory is the cache and the committed tree
metadata.

## Threads

`FileBackend` is `Send + Sync` and uses positioned reads/writes, so it can be
shared. `PageIo` uses a `Mutex<PageCache>`. `SharedDb` wraps `Database` in an
`RwLock`:

- multiple readers hold read guards;
- one writer holds the write guard;
- a read closure sees a consistent database, never a half-applied transaction.

The lower-level free list already stores `(page, version)` pairs and supports a
minimum-reader fence. `ch12_concurrency` tests that mechanism directly. The
`RwLock` is the process-level gate; the versioned free list remains the
building block for a lock-free reader snapshot, which the book explores with
`mmap` chunks.

## Rules followed by every crate

- `#![forbid(unsafe_code)]`.
- No `Rc<RefCell<...>>`; ownership is expressed with `&mut`, `Arc`, and
  disjoint field borrows.
- No `unwrap()` in library paths that can fail on user input; tests may
  `unwrap`.
- Keys and values are bounded by the on-disk format (1000 and 3000 bytes), and
  every conversion to `u16` is checked by construction or validated on load.
