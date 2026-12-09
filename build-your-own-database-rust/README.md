# Build Your Own Database — Rust Edition

A chapter-by-chapter Rust companion to **Build Your Own Database From Scratch**
by James Smith ([build-your-own.org/database](https://build-your-own.org/database/)).

The code grows from atomic file replacement to a durable copy-on-write B+tree
KV store, then to a small relational database with secondary indexes,
transactions, concurrent readers, a SQL-like parser, and a REPL.

This is an independent implementation of the same concepts. The book's prose
and Go source are not reproduced here; each chapter README is an original
summary of the Rust adaptation. If the book is useful to you, support the
author by buying a copy.

## Quick start

```bash
# interactive shell
cargo run -p ch14_sql --bin byodb -- /tmp/byodb-demo.db
```

```sql
create table users (
    id int64,
    name bytes,
    age int64,
    primary key (id),
    index (name),
    index (age)
);

insert into users values (1, 'ada', 36), (2, 'bob', 20), (3, 'cyd', 30);

select * from users index by age > 20 and age < 31;
select name, age + 1 from users index by name = 'ada';
update users set age = age + 1 filter id = 1;
delete from users filter id = 2;
```

The final binary is `ch14_sql`, but every code chapter is a standalone crate
with its own tests, so you can run a single step in isolation. The completed KV
store also has a small CLI:

```bash
cargo run -p ch07_freelist --bin kv -- /tmp/byodb.kv set hello world
cargo run -p ch07_freelist --bin kv -- /tmp/byodb.kv get hello
```

## Chapter map

| # | Chapter | Crate | Notes |
|---|---------|-------|-------|
| 01 | Files vs databases | [`ch01_files`](ch01_files/README.md) | atomic rename, directory fsync, checksummed log |
| 02 | Indexing | — | [docs/02_indexing.md](docs/02_indexing.md) |
| 03 | B-tree ideas | — | [docs/03_btree_ideas.md](docs/03_btree_ideas.md) |
| 04 | B+tree node and insertion | [`ch04_btree`](ch04_btree/README.md) | zero-copy nodes, splits, in-memory pager |
| 05 | B+tree deletion and testing | [`ch05_btree_delete`](ch05_btree_delete/README.md) | merges, model tests, invariants |
| 06 | Persist to disk | [`ch06_kv`](ch06_kv/README.md) | file backend, page cache, meta page, fsync |
| 07 | Free list | [`ch07_freelist`](ch07_freelist/README.md) | page reuse, durable free-list nodes |
| 08 | Rows and columns | [`ch08_records`](ch08_records/README.md) | records, order-preserving keys, tables |
| 09 | Range query | [`ch09_range`](ch09_range/README.md) | B+tree cursor, table scanner |
| 10 | Secondary indexes | [`ch10_secondary`](ch10_secondary/README.md) | index maintenance and index scans |
| 11 | Atomic transactions | [`ch11_transactions`](ch11_transactions/README.md) | begin/commit/abort over the KV |
| 12 | Concurrent readers and writer | [`ch12_concurrency`](ch12_concurrency/README.md) | `RwLock` gate, versioned free list |
| 13 | Query language parser | [`ch13_parser`](ch13_parser/README.md) | recursive descent, precedence, AST |
| 14 | Query language execution | [`ch14_sql`](ch14_sql/README.md) | evaluator, scans, DML, REPL |

Chapters 02 and 03 are conceptual in the book, so they are notes rather than
crates. Each later code crate copies the earlier modules forward and adds one
layer. That duplication is intentional: you can open `ch14_sql` and read the
whole database without jumping between packages.

## Memory management

This port is deliberately explicit about memory. There is no `unsafe`, no
garbage collector, and no `mmap`:

- **`Page`** is one 4 KiB heap allocation. **`Arc<Page>`** is the shared,
  read-only handle used by the cache, tree walks, and snapshots. Dropping the
  last handle frees the page deterministically.
- **`NodeRef<'a>`** is a zero-copy view over page bytes. It never builds an
  intermediate `Vec<Vec<u8>>` tree.
- **`PageCache`** is a bounded LRU cache. Evicting a cache entry cannot
  invalidate a page that a tree walk still holds, because the walk owns an
  `Arc`.
- **Copy-on-write**: an update builds new pages and switches the root. Old
  pages remain readable through their `Arc`s and are reclaimed by the free
  list.
- **The free list** is itself page-based and durable. It recycles deleted
  B+tree pages so the file does not grow forever.
- **Crash tests** use an in-memory file with separate volatile and durable
  bytes, so every `fsync` boundary can be tested without real power loss.

See [docs/memory-management.md](docs/memory-management.md) for the full
design, [docs/storage-format.md](docs/storage-format.md) for byte layouts, and
[docs/rust-vs-go.md](docs/rust-vs-go.md) for the Go-to-Rust mapping.

## Concurrency

The book's final design lets readers keep reading a snapshot while a writer
commits, using page version numbers and a minimum-reader fence. This port
implements the same copy-on-write pages and a versioned free list, tested
directly, and exposes a `SharedDb` built on `RwLock`:

- many readers may run at once;
- one writer is serialized;
- a read closure never observes a half-applied transaction.

The lower-level snapshot machinery is kept separate so the trade-off is
visible. See [ch12_concurrency/README.md](ch12_concurrency/README.md).

## Build and test

```bash
cargo build --workspace
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Every crate forbids `unsafe` code. Crash and fault-injection tests use only
`std`; there are no external services and no fixed ports.

## Repository layout

```text
build-your-own-database-rust/
├── Cargo.toml
├── rust-toolchain.toml
├── ch01_files/             # atomic files and logs
├── ch04_btree/             # node format + insertion
├── ch05_btree_delete/      # deletion + merging
├── ch06_kv/                # durable append-only KV
├── ch07_freelist/          # page reuse + KV CLI
├── ch08_records/           # tables and records
├── ch09_range/             # cursor and range scans
├── ch10_secondary/         # secondary indexes
├── ch11_transactions/      # atomic transactions
├── ch12_concurrency/       # shared DB, versioned free list
├── ch13_parser/            # SQL-like parser
├── ch14_sql/               # executor + REPL
└── docs/
    ├── 02_indexing.md
    ├── 03_btree_ideas.md
    ├── architecture.md
    ├── memory-management.md
    ├── rust-vs-go.md
    ├── storage-format.md
    └── testing.md
```

## Reading order

1. Read the matching chapter in the book.
2. Read the chapter README here for the Rust-specific choices.
3. Run the crate and its tests.
4. Compare with the previous crate to see what the chapter added.

## Copyright

The original book and its Go source are © James Smith, available at
<https://build-your-own.org/database/>. This repository is an independent Rust
companion: it links to the book, summarizes concepts in its own words, and
implements the same exercises. It does not reproduce the book's text. If you
find the book useful, buy a copy.
