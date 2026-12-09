//! The event loop itself.
//!
//! One thread, one `poll(2)` call per iteration. Connection state is stored in
//! `Conn` so a request can span multiple loop iterations without blocking the
//! thread.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, AsRawFd, RawFd};

use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

use crate::buffer::Buffer;
use crate::db::Db;
use crate::protocol::MAX_MSG;
use crate::request::parse_request;
use crate::value::{ERR_TOO_BIG, Value};

struct Conn {
    stream: TcpStream,
    // Application intent, read by the event loop.
    want_read: bool,
    want_write: bool,
    want_close: bool,
    // Data waiting to be parsed / written.
    incoming: Buffer,
    outgoing: Buffer,
}

impl Conn {
    fn new(stream: TcpStream) -> Self {
        // Small request-response messages should not wait for delayed ACKs.
        let _ = stream.set_nodelay(true);
        Self {
            stream,
            want_read: true,
            want_write: false,
            want_close: false,
            incoming: Buffer::new(),
            outgoing: Buffer::new(),
        }
    }
}

pub fn run(addr: &str) -> io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    println!("listening on {}", listener.local_addr()?);
    io::stdout().flush()?;

    // Indexed by fd. A slot is None when the connection is closed.
    let mut conns: Vec<Option<Conn>> = Vec::new();
    let mut db = Db::new();

    loop {
        let events = poll_once(&listener, &conns)?;

        if events[0].1.intersects(PollFlags::POLLIN) {
            accept_all(&listener, &mut conns)?;
        }

        for &(fd, ready) in &events[1..] {
            let index = fd as usize;
            let Some(slot) = conns.get_mut(index) else {
                continue;
            };
            let Some(mut conn) = slot.take() else {
                continue;
            };

            if ready.intersects(PollFlags::POLLIN) {
                handle_read(&mut conn, &mut db);
            }
            if !conn.want_close && ready.intersects(PollFlags::POLLOUT) && conn.want_write {
                handle_write(&mut conn);
            }
            if ready.intersects(PollFlags::POLLERR | PollFlags::POLLNVAL) {
                conn.want_close = true;
            }

            if conn.want_close {
                conns[index] = None;
            } else {
                conns[index] = Some(conn);
            }
        }
    }
}

/// Build the `poll(2)` argument list, block, then copy the results out.
///
/// The copy is deliberate: `PollFd` borrows the sockets, so the borrow must end
/// before the event loop mutates `conns`.
fn poll_once(
    listener: &TcpListener,
    conns: &[Option<Conn>],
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

    loop {
        match poll(&mut pollfds, PollTimeout::NONE) {
            Ok(_) => break,
            Err(Errno::EINTR) => continue, // a signal, not an error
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

fn accept_all(listener: &TcpListener, conns: &mut Vec<Option<Conn>>) -> io::Result<()> {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                let fd = stream.as_raw_fd() as usize;
                if conns.len() <= fd {
                    conns.resize_with(fd + 1, || None);
                }
                conns[fd] = Some(Conn::new(stream));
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

fn handle_read(conn: &mut Conn, db: &mut Db) {
    let mut buf = [0u8; 64 * 1024];
    match conn.stream.read(&mut buf) {
        Ok(0) => {
            conn.want_close = true;
            return;
        }
        Ok(n) => {
            conn.incoming.append(&buf[..n]);
            // A single read may contain many pipelined messages.
            while try_one_request(conn, db) {}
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
        // In a request-response protocol the peer is normally reading, so try
        // the write immediately instead of waiting for the next poll wakeup.
        handle_write(conn);
    }
}

/// Parse and execute one request. Return false when more bytes are needed.
fn try_one_request(conn: &mut Conn, db: &mut Db) -> bool {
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

    let mut body = db.execute(&cmd).encode();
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
