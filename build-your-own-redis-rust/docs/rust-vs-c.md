# Rust vs C: how the port maps

The book's C code uses intrusive data structures and raw syscalls. Rust can
express the same designs, but the safe version usually changes *where the
links live*. This page records every deliberate adaptation.

## Data structures

### Intrusive nodes → arena indices

C embeds a node in the data and recovers the data with `container_of`:

```c
struct Entry { struct HNode node; char *key; char *val; };
struct Entry *e = container_of(node, struct Entry, node);
```

Rust stores all nodes in a `Vec` and links them by index:

```rust
let nodes: Vec<Entry> = ...;
let next: Option<usize> = nodes[id].hash.next;
```

Why indices?

- Moving a `Vec<Entry>` does not invalidate links.
- One node can be in a hashtable and an AVL tree at the same time.
- No `unsafe`, no `Rc<RefCell<...>>`, no parent-pointer aliasing.
- A free list reuses slots after deletion.

The price is one extra indirection per link and a slightly less literal match
to the C code.

### `container_of` → link-access traits

The C hashtable knows nothing about `Entry`; it only manipulates `HNode`. Rust
does the same with a trait:

```rust
pub trait HashNode {
    fn hash_link(&self) -> &HashLink;
    fn hash_link_mut(&mut self) -> &mut HashLink;
}
```

`HashLink` contains the hash code and the `next` index. `Entry` and `ZNode`
implement the trait. The table operates on `&mut [N]` where `N: HashNode`.

The AVL tree uses the same pattern with `AvlNodeAccess`. `ZNode` embeds both a
`HashLink` and an `AvlNode`, which is the safe equivalent of the book's
multi-index intrusive node.

### Flexible array member → `Vec<u8>`

The C sorted-set node allocates `sizeof(ZNode) + name_len` and stores the name
in `char name[0]`. Rust uses `name: Vec<u8>`, which is one extra allocation per
node but keeps ownership and bounds checking obvious. A lower-level port could
use a boxed slice or an arena of bytes if profiling justified it.

### `malloc`/`free` → arena + free list

Each structure owns a `Vec<Node>` and a `Vec<usize>` of free slots. Allocation
pops a free slot or pushes a new one; deletion resets the slot and pushes it
back. `std::mem::take` moves the old value out so its destructor runs at the
right time.

### `std::map` in chapter 07 → custom `HMap` in chapter 08

The early KV server uses `std::collections::HashMap` as a placeholder. Chapter
08 replaces it with the book's chaining table and progressive rehashing. The
tests compare the custom table against `HashMap` under random operations.

## Networking and IO

| C | Rust |
|---|------|
| `socket`, `bind`, `listen` | `TcpListener::bind` |
| `accept` | `TcpListener::accept` |
| `connect` | `TcpStream::connect` |
| `read`/`write` | `Read`/`Write` traits |
| `fcntl(O_NONBLOCK)` | `set_nonblocking(true)` |
| `EAGAIN` | `ErrorKind::WouldBlock` |
| `EINTR` | `ErrorKind::Interrupted` |
| `poll` | `nix::poll::poll` |
| `SO_REUSEADDR` | set by `TcpListener::bind` on Unix |
| `TCP_NODELAY` | `set_nodelay(true)` |

`read_full` remains explicit in chapters 04-07 because it is the lesson. The
non-blocking event loop cannot use it; it parses from a buffer instead.

### Nagle and delayed ACK

The first many-key integration test was extremely slow. The cause was not the
hashtable: the client wrote a four-byte header and a payload in two small
writes. Nagle plus delayed ACK can add tens of milliseconds per round trip.
The fix is part of the port:

- `write_message` builds one frame and calls `write_all` once.
- accepted connections call `set_nodelay(true)`.
- test clients call `set_nodelay(true)`.

This is a useful reminder that "the network is reliable until you measure it."

## Errors and lifetimes

| C | Rust |
|---|------|
| `errno` + negative return | `io::Result<T>` |
| `NULL` | `Option<T>` |
| `goto L_DONE` cleanup | `Drop` |
| `pthread_mutex_t` | `std::sync::Mutex` |
| `pthread_cond_t` | `std::sync::Condvar` |
| `clock_gettime(CLOCK_MONOTONIC)` | `Instant` |
| `calloc` zeroing | `vec![None; n]` |

The `calloc` row is a real difference. C's `calloc` can defer zeroing of large
allocations until first touch, which makes a large table resize cheap at the
moment of allocation. Rust's `vec![None; n]` initializes eagerly. This port
keeps the safe version and notes the tradeoff; a production port could use
`mmap` or a specialized allocator if the pause mattered.

## Concurrency

The thread pool uses the same condition-variable loop as the book:

```mermaid
flowchart LR
    P[event loop / producer] -->|lock, push job, notify_one| Q[(job queue)]
    Q -->|wait while empty| W1[worker 1]
    Q --> W2[worker 2]
    W1 -->|pop, unlock, run| J[drop large zset]
    W2 --> J
```

Rust's `Mutex` is not recursive and its guard is released by `drop`, which
makes the "unlock before running the job" step explicit in the code.

## What stays the same

- The wire protocol, command semantics, and chapter order.
- The progressive rehashing algorithm and load factor.
- The AVL rotations, parent pointers, and subtree-size augmentation.
- The rank-difference offset algorithm.
- The min-heap indexing and TTL work limit.
- The decision to offload only large destructors to the pool.
