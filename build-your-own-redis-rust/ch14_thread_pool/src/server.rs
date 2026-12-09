//! Chapter 12: the event loop with idle-connection timers.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, AsRawFd, RawFd};

use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

use crate::buffer::Buffer;
use crate::db::Db;
use crate::protocol::MAX_MSG;
use crate::request::parse_request;
use crate::thread_pool::ThreadPool;
use crate::timer::Clock;
use crate::value::{ERR_TOO_BIG, Value};

const DEFAULT_IDLE_TIMEOUT_MS: u64 = 10_000;

struct Conn {
    stream: TcpStream,
    want_read: bool,
    want_write: bool,
    want_close: bool,
    incoming: Buffer,
    outgoing: Buffer,
    // Idle timer state. The list is ordered by last activity.
    last_active_ms: u64,
    idle_prev: Option<usize>,
    idle_next: Option<usize>,
}

impl Conn {
    fn new(stream: TcpStream, now_ms: u64) -> Self {
        // Small request-response messages should not wait for delayed ACKs.
        let _ = stream.set_nodelay(true);
        Self {
            stream,
            want_read: true,
            want_write: false,
            want_close: false,
            incoming: Buffer::new(),
            outgoing: Buffer::new(),
            last_active_ms: now_ms,
            idle_prev: None,
            idle_next: None,
        }
    }
}

/// Intrusive doubly-linked list of connection slots, ordered by activity.
/// A head/tail pair avoids the book's dummy node, which is awkward without a
/// spare `TcpStream`.
#[derive(Default)]
struct IdleList {
    head: Option<usize>,
    tail: Option<usize>,
}

impl IdleList {
    fn push_back(&mut self, conns: &mut [Option<Conn>], index: usize) {
        let prev = self.tail;
        {
            let Some(conn) = conns[index].as_mut() else {
                return;
            };
            conn.idle_prev = prev;
            conn.idle_next = None;
        }

        match prev {
            Some(prev_index) => {
                if let Some(prev_conn) = conns[prev_index].as_mut() {
                    prev_conn.idle_next = Some(index);
                }
            }
            None => self.head = Some(index),
        }
        self.tail = Some(index);
    }

    fn detach(&mut self, conns: &mut [Option<Conn>], index: usize) {
        let (prev, next) = match conns.get(index).and_then(Option::as_ref) {
            Some(conn) => (conn.idle_prev, conn.idle_next),
            None => return,
        };

        match prev {
            Some(prev_index) => {
                if let Some(prev_conn) = conns[prev_index].as_mut() {
                    prev_conn.idle_next = next;
                }
            }
            None => self.head = next,
        }

        match next {
            Some(next_index) => {
                if let Some(next_conn) = conns[next_index].as_mut() {
                    next_conn.idle_prev = prev;
                }
            }
            None => self.tail = prev,
        }

        if let Some(conn) = conns[index].as_mut() {
            conn.idle_prev = None;
            conn.idle_next = None;
        }
    }
}

pub fn run(addr: &str, idle_timeout_ms: u64, threads: usize) -> io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    println!("listening on {}", listener.local_addr()?);
    io::stdout().flush()?;

    let clock = Clock::new();
    let pool = ThreadPool::new(threads);
    let mut conns: Vec<Option<Conn>> = Vec::new();
    let mut idle = IdleList::default();
    let mut db = Db::new();

    loop {
        let timeout_ms = next_timer_ms(&clock, &conns, &idle, idle_timeout_ms, &db);
        let events = poll_once(&listener, &conns, timeout_ms)?;

        if events[0].1.intersects(PollFlags::POLLIN) {
            accept_all(&listener, &mut conns, &clock, &mut idle)?;
        }

        for &(fd, ready) in &events[1..] {
            if ready.is_empty() {
                continue;
            }

            let index = fd as usize;
            let Some(slot) = conns.get_mut(index) else {
                continue;
            };
            let Some(conn) = slot.take() else {
                continue;
            };

            // Put the connection back so the list helpers can see its links.
            conns[index] = Some(conn);
            idle.detach(&mut conns, index);

            let mut conn = conns[index].take().expect("connection was just checked");
            let now_ms = clock.now_ms();
            conn.last_active_ms = now_ms;

            if ready.intersects(PollFlags::POLLIN) {
                handle_read(&mut conn, &mut db, now_ms, &pool);
            }
            if !conn.want_close && ready.intersects(PollFlags::POLLOUT) && conn.want_write {
                handle_write(&mut conn);
            }
            if ready.intersects(PollFlags::POLLERR | PollFlags::POLLNVAL) {
                conn.want_close = true;
            }

            if conn.want_close {
                // Drop the connection; `conns[index]` is already None, so this
                // closes the socket and releases the fd.
                continue;
            }

            conns[index] = Some(conn);
            idle.push_back(&mut conns, index);
        }

        process_idle_timers(&clock, &mut conns, &mut idle, idle_timeout_ms);
        db.process_timers(clock.now_ms(), Some(&pool));
    }
}

fn poll_once(
    listener: &TcpListener,
    conns: &[Option<Conn>],
    timeout_ms: Option<u64>,
) -> io::Result<Vec<(RawFd, PollFlags)>> {
    let mut pollfds = Vec::with_capacity(conns.len() + 1);
    pollfds.push(PollFd::new(listener.as_fd(), PollFlags::POLLIN));

    for conn in conns.iter().flatten() {
        let mut events = PollFlags::POLLERR;
        if conn.want_read {
            events |= PollFlags::POLLIN;
        }
        if conn.want_write {
            events |= PollFlags::POLLOUT;
        }
        pollfds.push(PollFd::new(conn.stream.as_fd(), events));
    }

    let timeout = match timeout_ms {
        None => PollTimeout::NONE,
        Some(ms) => {
            PollTimeout::try_from(ms.min(i32::MAX as u64)).expect("timeout was clamped to i32::MAX")
        }
    };

    loop {
        match poll(&mut pollfds, timeout) {
            Ok(_) => break,
            Err(Errno::EINTR) => continue,
            Err(err) => return Err(io::Error::from_raw_os_error(err as i32)),
        }
    }

    Ok(pollfds
        .iter()
        .map(|pfd| {
            (
                pfd.as_fd().as_raw_fd(),
                pfd.revents().unwrap_or_else(PollFlags::empty),
            )
        })
        .collect())
}

fn accept_all(
    listener: &TcpListener,
    conns: &mut Vec<Option<Conn>>,
    clock: &Clock,
    idle: &mut IdleList,
) -> io::Result<()> {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                let fd = stream.as_raw_fd() as usize;
                if conns.len() <= fd {
                    conns.resize_with(fd + 1, || None);
                }
                conns[fd] = Some(Conn::new(stream, clock.now_ms()));
                idle.push_back(conns, fd);
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => {
                eprintln!("accept() error: {err}");
                return Ok(());
            }
        }
    }
}

/// Milliseconds until the nearest idle timer, or None if there are no timers.
fn next_timer_ms(
    clock: &Clock,
    conns: &[Option<Conn>],
    idle: &IdleList,
    idle_timeout_ms: u64,
    db: &Db,
) -> Option<u64> {
    let now_ms = clock.now_ms();
    let mut next_ms = u64::MAX;

    if let Some(head) = idle.head
        && let Some(conn) = conns.get(head).and_then(Option::as_ref)
    {
        next_ms = conn.last_active_ms.saturating_add(idle_timeout_ms);
    }

    if let Some(expiration) = db.next_expiration() {
        next_ms = next_ms.min(expiration);
    }

    (next_ms != u64::MAX).then(|| next_ms.saturating_sub(now_ms))
}

/// Close connections whose idle timer has expired.
fn process_idle_timers(
    clock: &Clock,
    conns: &mut [Option<Conn>],
    idle: &mut IdleList,
    idle_timeout_ms: u64,
) {
    let now_ms = clock.now_ms();

    while let Some(head) = idle.head {
        let Some(conn) = conns.get(head).and_then(Option::as_ref) else {
            break;
        };
        let deadline = conn.last_active_ms.saturating_add(idle_timeout_ms);
        if deadline >= now_ms {
            break;
        }

        eprintln!("removing idle connection: {head}");
        idle.detach(conns, head);
        conns[head] = None;
    }
}

fn handle_read(conn: &mut Conn, db: &mut Db, now_ms: u64, pool: &ThreadPool) {
    let mut buf = [0u8; 64 * 1024];
    match conn.stream.read(&mut buf) {
        Ok(0) => {
            conn.want_close = true;
            return;
        }
        Ok(n) => {
            conn.incoming.append(&buf[..n]);
            while try_one_request(conn, db, now_ms, pool) {}
        }
        Err(err) if err.kind() == ErrorKind::WouldBlock => {}
        Err(err) if err.kind() == ErrorKind::Interrupted => {}
        Err(err) => {
            eprintln!("read() error: {err}");
            conn.want_close = true;
            return;
        }
    }

    if !conn.outgoing.is_empty() {
        conn.want_read = false;
        conn.want_write = true;
        handle_write(conn);
    }
}

fn try_one_request(conn: &mut Conn, db: &mut Db, now_ms: u64, pool: &ThreadPool) -> bool {
    let data = conn.incoming.as_slice();
    if data.len() < 4 {
        return false;
    }

    let len = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    if len > MAX_MSG {
        conn.want_close = true;
        return false;
    }
    if data.len() < 4 + len {
        return false;
    }

    let cmd = match parse_request(&data[4..4 + len]) {
        Ok(cmd) => cmd,
        Err(_) => {
            conn.want_close = true;
            return false;
        }
    };

    let mut body = db.execute(&cmd, now_ms, Some(pool)).encode();
    if body.len() > MAX_MSG {
        body = Value::error(ERR_TOO_BIG, "response is too big.").encode();
    }
    if body.len() > MAX_MSG {
        conn.want_close = true;
        return false;
    }

    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    conn.outgoing.append(&frame);
    conn.incoming.consume(4 + len);
    true
}

fn handle_write(conn: &mut Conn) {
    if conn.outgoing.is_empty() {
        conn.want_read = true;
        conn.want_write = false;
        return;
    }

    match conn.stream.write(conn.outgoing.as_slice()) {
        Ok(0) => {
            conn.want_close = true;
        }
        Ok(n) => {
            conn.outgoing.consume(n);
            if conn.outgoing.is_empty() {
                conn.want_read = true;
                conn.want_write = false;
            }
        }
        Err(err) if err.kind() == ErrorKind::WouldBlock => {}
        Err(err) if err.kind() == ErrorKind::Interrupted => {}
        Err(err) => {
            eprintln!("write() error: {err}");
            conn.want_close = true;
        }
    }
}

pub fn default_idle_timeout_ms() -> u64 {
    DEFAULT_IDLE_TIMEOUT_MS
}
