# Architecture

This page describes the final server (`ch14_thread_pool`). Earlier chapters
are subsets of the same design.

## Component graph

```mermaid
graph TD
    Client[TCP client] -->|bytes| Listener[TcpListener]
    Listener --> EventLoop[Event loop: poll]
    EventLoop --> ConnArena[Connection arena indexed by fd]
    EventLoop --> IdleList[Idle timer list]
    EventLoop --> Db[Db]
    EventLoop --> Pool[Thread pool]
    Db --> HMap[Progressive chaining hashtable]
    Db --> ZSet[Sorted sets]
    ZSet --> ZHash[Hashtable by member name]
    ZSet --> ZTree[AVL tree by score, name]
    Db --> Heap[TTL min-heap]
    Heap -. expiry entry ids .-> Db
    Pool --> Drop[Drop large zsets off the event loop]
```

The event loop is single-threaded. The only other threads are the fixed pool
workers, and they never touch the database; they only drop detached values.

## Request lifecycle

```mermaid
sequenceDiagram
    participant C as Client
    participant E as Event loop
    participant B as Conn buffers
    participant P as Parser/DB
    participant W as Socket writer

    C->>E: TCP bytes
    E->>B: non-blocking read, append
    loop while a complete frame exists
        B->>P: parse request
        P-->>B: append TLV response
    end
    alt output buffer non-empty
        E->>W: optimistic write
        W-->>C: bytes (maybe partial)
    else no complete request yet
        E->>E: wait for more readiness
    end
```

Important details:

- A read may contain many pipelined requests; the loop keeps parsing until the
  input buffer has no complete frame.
- A write may be partial; the remaining bytes stay in `outgoing` and the
  connection asks `poll` for `POLLOUT` next iteration.
- In a request-response protocol, the server optimistically writes immediately
  after reading. `WouldBlock` is normal and leaves `want_write` set.
- EOF (`read == 0`) or a socket error closes the connection. Closing a
  connection removes it from the idle list first.

## Connection state

```text
Conn {
    stream: TcpStream
    want_read / want_write / want_close
    incoming: Buffer
    outgoing: Buffer
    last_active_ms
    idle_prev / idle_next
}
```

Connections live in `Vec<Option<Conn>>` indexed by file descriptor. The fd is
small on Unix, so the vector is dense. The idle list stores fd indices, not
pointers, and is ordered by last activity.

## Data structures

### Hashtable (`hashtable.rs`)

```mermaid
flowchart TD
    I[insert] --> N[insert into newer]
    N --> L{load factor at least 8?}
    L -->|yes| T[older = newer; newer = 2x]
    L -->|no| H[help rehash up to 128 nodes]
    T --> H
    H --> D{done?}
    D -->|yes| F[free old table]
    D -->|no| R[keep migrate_pos for next operation]
```

- Chaining table: each bucket is the head of a singly linked list.
- `HashLink` stores `hcode` and `next` index.
- `newer` receives all inserts; `older` is drained 128 nodes at a time.
- Lookups and deletes search `newer`, then `older`.
- `delete_id` unlinks by id in O(chain length); `delete` looks up first.
- The table never allocates a node; the caller owns the arena.

### AVL tree (`avl.rs`)

- Each node stores `left`, `right`, `parent`, `height`, and `cnt`.
- `cnt` is the subtree size, which makes the tree an order-statistic tree.
- Insert attaches at the leaf, then `fix_from` walks to the root, updating
  height/count and rotating when the height difference is 2.
- Delete with two children detaches the successor, copies the deleted node's
  links and auxiliary data into the successor, and attaches it to the parent.
- `offset(node, d)` uses rank differences: it walks up to a common ancestor
  and down once, O(log N) regardless of `d`.
- `rank(node)` sums left-subtree sizes while walking to the root.

```mermaid
flowchart LR
    A[insert leaf] --> B[update node]
    B --> C{height diff 2?}
    C -->|no| D{parent exists?}
    C -->|left heavy| E[fix_left: maybe double rotation]
    C -->|right heavy| F[fix_right: maybe double rotation]
    E --> D
    F --> D
    D -->|yes| G[move to parent]
    G --> B
    D -->|no| H[new root]
```

### Sorted set (`zset.rs`)

```mermaid
graph LR
    Node[ZNode: score, name, HashLink, AvlNode]
    Hash[Hashtable by name] -->|index| Node
    Tree[AVL by score, name] -->|index| Node
```

- One arena of `ZNode`; both indexes store indices into it.
- `ZADD` on an existing member deletes the AVL node, updates the score, and
  reinserts it. The hashtable link is untouched.
- `ZQUERY` seeks with a tree search, applies `offset`, then walks successors.
- Equal scores are ordered by member bytes, so `(score, name)` is a total
  order for non-NaN scores.

### TTL min-heap (`heap.rs`)

- Array-encoded binary min-heap keyed by `expire_at_ms`.
- `positions[entry_id]` maps an entry back to its heap slot, so an existing
  TTL can be updated or removed in O(log N).
- `remove_at` swaps with the last item, pops, and repairs the heap.
- `Db::process_timers` deletes at most 2000 expired keys per loop iteration.
  If more remain, the next `poll` timeout is 0, so the loop immediately
  continues without blocking but still interleaves IO readiness.

### Thread pool (`thread_pool.rs`)

- `Mutex<VecDeque<Box<dyn FnOnce + Send>>>` + `Condvar`.
- Workers wait while the queue is empty; the producer pushes and calls
  `notify_one`.
- `Drop` sets a shutdown flag, broadcasts, and joins.
- `DEL` offloads a zset only when it has more than 1000 members; `UNLINK`
  always offloads. This avoids context switches for small values.

## Complexity summary

| Operation | Average | Worst | Structure |
|-----------|---------|-------|-----------|
| KV lookup | O(1) | O(N) | hashtable |
| KV insert/delete | O(1) amortized | O(N) | hashtable + rehash slice |
| ZSET point lookup | O(1) | O(N) | hashtable |
| ZSET seek | O(log N) | O(log N) | AVL |
| ZSET rank/offset | O(log N) | O(log N) | augmented AVL |
| ZSET update score | O(log N) | O(N) | AVL delete + insert |
| TTL add/update/remove | O(log N) | O(log N) | heap |
| Expire nearest | O(1) | O(1) | heap peek |
| Idle timer update | O(1) | O(1) | doubly linked list |

The hashtable worst case is a malicious collision set; the hash is FNV-1a, not
collision-resistant. The book's focus is latency under normal load, not
adversarial inputs.

## Failure handling

- `WouldBlock` / `Interrupted` are normal; retry later.
- EOF closes the connection.
- A frame length above `MAX_MSG` closes the connection.
- A malformed argument list closes the connection (protocol error).
- An unknown command returns a TLV error and keeps the connection open.
- A response above `MAX_MSG` is replaced by a `response too big` error if
  possible; otherwise the connection closes.
- A poisoned mutex means a worker panicked; the server currently treats it as
  fatal. A production server would log and restart the pool.
