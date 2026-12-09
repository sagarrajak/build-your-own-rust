//! Chapter 14: a fixed-size thread pool built from a mutex, a condition
//! variable, and a FIFO queue.
//!
//! The event loop is the producer; workers are consumers. A worker sleeps on
//! an empty queue and is woken by `notify_one()` when a job is pushed.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct Shared {
    queue: Mutex<VecDeque<Job>>,
    not_empty: Condvar,
    shutdown: AtomicBool,
}

pub struct ThreadPool {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl ThreadPool {
    pub fn new(threads: usize) -> Self {
        assert!(threads > 0, "thread pool needs at least one worker");
        let shared = Arc::new(Shared::default());
        let mut workers = Vec::with_capacity(threads);

        for _ in 0..threads {
            let shared = Arc::clone(&shared);
            workers.push(thread::spawn(move || worker(shared)));
        }

        Self { shared, workers }
    }

    pub fn queue(&self, job: impl FnOnce() + Send + 'static) {
        let mut queue = self
            .shared
            .queue
            .lock()
            .expect("thread pool mutex poisoned");
        queue.push_back(Box::new(job));
        self.shared.not_empty.notify_one();
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.not_empty.notify_all();

        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn worker(shared: Arc<Shared>) {
    loop {
        let job = {
            let mut queue = shared.queue.lock().expect("thread pool mutex poisoned");
            while queue.is_empty() {
                if shared.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                queue = shared
                    .not_empty
                    .wait(queue)
                    .expect("thread pool condvar poisoned");
            }
            queue.pop_front().expect("queue was checked non-empty")
        };

        job();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn runs_every_job() {
        let counter = Arc::new(AtomicUsize::new(0));
        let pool = ThreadPool::new(4);

        for _ in 0..100 {
            let counter = Arc::clone(&counter);
            pool.queue(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            });
        }

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while counter.load(Ordering::SeqCst) != 100 {
            assert!(std::time::Instant::now() < deadline, "jobs did not finish");
            thread::sleep(Duration::from_millis(5));
        }

        drop(pool);
        assert_eq!(counter.load(Ordering::SeqCst), 100);
    }

    #[test]
    fn shutdown_lets_workers_exit() {
        let pool = ThreadPool::new(2);
        drop(pool); // would hang here if workers ignored `shutdown`
    }

    #[test]
    fn jobs_can_send_results_back() {
        let (tx, rx) = mpsc::channel();
        let pool = ThreadPool::new(1);

        pool.queue(move || tx.send(42).unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 42);
    }
}
