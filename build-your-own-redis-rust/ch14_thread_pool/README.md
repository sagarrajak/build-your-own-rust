# 14 — Thread Pool

Original chapter: <https://build-your-own.org/redis/14_thread.html>

## What this crate adds

A fixed-size worker pool for work that must not block the event loop. The
concrete use case is deleting a large sorted set: dropping it is O(N), and a
million-member zset would otherwise freeze the server.

- `ThreadPool` = `Mutex<VecDeque<Job>>` + `Condvar` + N workers;
- `DEL` offloads only if the zset has more than 1,000 members;
- `UNLINK` always offloads;
- workers never touch the database; they only drop detached values;
- `Drop` sets a shutdown flag, broadcasts, and joins.

```mermaid
flowchart LR
    E[event loop] -->|lock, push job, notify_one| Q[(job queue)]
    Q -->|pop| W1[worker 1]
    Q -->|pop| W2[worker 2]
    Q -->|pop| W3[worker 3]
    W1 --> D[drop detached zset]
    W2 --> D
    W3 --> D
    E -->|continue serving| C[clients]
```

## Producer-consumer details

```text
worker:
  lock(queue)
  while queue is empty:
      if shutdown: return
      wait(cond, queue)     # releases lock while sleeping
  job = pop_front(queue)
  unlock(queue)
  job()
```

The condition is always checked in a loop. A wakeup does not guarantee that
this worker gets the job; another worker may consume it first.

`notify_one` is enough because one job wakes one worker. If a producer enqueues
many jobs at once, it calls `notify_one` per job.

## Run

```bash
cargo run -p ch14_thread_pool --bin ch14_server -- --threads 4
```

## Tests

```bash
cargo test -p ch14_thread_pool
```

- 100 jobs all run;
- shutdown joins workers instead of hanging;
- a job can send its result through a channel;
- `UNLINK` on a 1,500-member zset leaves the server responsive;
- `DEL` on a 1,200-member zset works;
- every command family still works together.

## Exercises

- Add a bounded queue: block the producer when the queue is full, with a
  second condition variable.
- Send a result back to the event loop. A Unix pipe is the traditional
  wakeup: the event loop polls the read end, the worker writes one byte.
- Add a real `RESP` adapter while keeping the book's binary protocol for the
  chapter servers.
- Make the pool size and the large-zset threshold configurable.
- Add `ZCOUNT` or `ZREMRANGEBYSCORE`; both are range queries over the AVL tree.
