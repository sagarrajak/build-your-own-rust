# 05 — Concurrent IO Models

Original chapter: <https://build-your-own.org/redis/05_event_loop_intro.html>

## The problem

A request-response server must wait for many clients. While it waits on one
socket, it should still serve the others. There are three classic answers:

| Model | Wait mechanism | Cost |
|-------|----------------|------|
| Thread per connection | blocking `read` in each thread | stack memory, context switches, short-lived connections |
| Process per connection | blocking `read` in each process | even heavier |
| Event loop | readiness API + non-blocking IO | one thread, explicit state machine |

The book chooses the event loop because it scales to many mostly-idle
connections and because it teaches the mechanism that NGINX, Redis, and Go's
runtime use internally.

## Readiness, not data

`poll(2)` does not move data. It answers: *which of these file descriptors can
I read or write without blocking right now?*

```mermaid
flowchart TD
    A[build fd list from want_read / want_write] --> B[poll blocks]
    B --> C{ready fds}
    C -->|readable| D[read until WouldBlock]
    C -->|writable| E[write until WouldBlock or empty]
    D --> F[parse + process + buffer output]
    E --> G[remove written bytes]
    F --> A
    G --> A
```

Three OS pieces are involved:

1. **Readiness notification** — `poll`, `epoll`, `kqueue`.
2. **Non-blocking read** — consume from the kernel receive buffer.
3. **Non-blocking write** — append to the kernel send buffer, possibly a
   partial write.

## Why an event loop needs buffers

A request can arrive in several chunks, so input must be buffered until the
parser sees a complete frame. A response can be larger than the kernel send
buffer, so output must be buffered until the socket is writable again.

This is why `Conn` has `incoming` and `outgoing` buffers and why a request can
span multiple loop iterations.

## Readiness APIs

| API | Platform | Notes |
|-----|----------|-------|
| `select` | portable | 1024-fd limit; avoid |
| `poll` | POSIX | simple; passes the fd list every call |
| `epoll` | Linux | kernel-side fd set; scales better |
| `kqueue` | BSD/macOS | batch updates |

This port uses `poll` through `nix::poll`, matching the book. A production
Linux server would likely use `epoll` or `io_uring`.

## Files are different

Readiness APIs work for sockets, pipes, and some special fds. Disk files are
always reported ready, but the actual read can still block. File IO therefore
belongs in a thread pool (chapter 14), not in the event loop.

## The tradeoff

The event loop is fast and memory-efficient, but every operation must be split
into small, non-blocking steps. That is why later chapters add:

- progressive hashtable rehashing (no single O(N) resize);
- bounded timer work per iteration;
- a worker pool for O(N) destructors.

This theme — **control the worst case, not just the average** — is the core of
the second half of the book.
