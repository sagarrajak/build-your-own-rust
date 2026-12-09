# Rust vs Go: the adaptations

The book is written in Go. The port keeps the concepts and the on-disk ideas,
but changes the ownership model.

| Go | Rust |
|---|---|
| `BNode []byte` with index arithmetic | `NodeRef<'a>` + `NodeBuilder` |
| GC-managed slices | `Page`, `Arc<Page>`, `PageSlice`-style guards |
| `mmap` read-only chunks | `FileBackend::read_at` + bounded `PageCache` |
| `map[uint64][]byte` for pending pages | `BTreeMap<PageId, Arc<Page>>` |
| callback fields `get/new/del` | `PageManager` trait |
| `[]byte` return values | borrowed `&[u8]`, `Vec<u8>`, or `PageSlice` |
| `fsync` via `syscall` | `File::sync_all` |
| `pwritev` | one `write_all_at` per page + one sync |
| `sync.Mutex` | `Mutex`, `RwLock` |
| `heap.Interface` | `BTreeMap<version, count>` / sorted collection |
| `errors.New`/`fmt.Errorf` | one `Error` enum with typed variants |
| `nil` slice meaning “not found” | `Option<T>` |
| `defer` cleanup | `Drop`, including `DbTx` auto-abort |

## Why callbacks became a trait

Go's `BTree` stores `get`, `new`, and `del` function fields. Rust cannot have
those closures capture the same mutable pager that the tree also uses without
shared mutability. A trait is the safe equivalent:

```rust
pub trait PageManager {
    fn get(&self, id: PageId) -> Result<Arc<Page>>;
    fn alloc(&mut self, page: Page) -> Result<PageId>;
    fn free(&mut self, id: PageId) -> Result<()>;
}
```

The tree takes `&mut impl PageManager`. `get` returns an owned `Arc`, so the
borrow of the manager ends before the next allocation. That is the key to
recursive insert/delete without `RefCell` or unsafe aliasing.

## Why the table cache disappeared

Early chapters cache `TableDef` values in a `HashMap`. The concurrency chapter
needs read-only methods on `&Database`, so the cache was removed rather than
wrapped in a lock. Loading a small definition from the KV is cheap and keeps
`get`/`scan` usable through an `RwLock` read guard.

## What is deliberately different

- **No `mmap`.** See [memory-management.md](memory-management.md).
- **`RwLock` gate.** The book's final concurrency model lets readers run during
  a writer's commit. The Rust port keeps the copy-on-write pages and versioned
  free list but uses an `RwLock` for the public `SharedDb`. This is a
  deliberate simplicity/correctness trade-off, documented in
  [ch12_concurrency/README.md](../ch12_concurrency/README.md).
- **Binary table definitions, not JSON.** Zero dependencies and a smaller
  surface area.
- **`LIMIT offset, count`** follows SQL conventions, where `count` is a row
  count. The book's scanner describes an end index; the executor applies the
  count after filtering.

## Error style

There is one `Error` enum per chapter crate. Variants cover IO, corruption,
page pointers, key/value limits, table definitions, parsing, query evaluation,
and poisoned locks. `Result<T>` is the crate alias. Library code propagates
errors with `?`; tests are allowed to `unwrap`.
