//! Chapter 03: the smallest useful TCP server.
//!
//! This intentionally has the same limitations as the book's first server:
//! it serves one connection at a time, reads once, writes once, and ignores
//! partial reads/writes. Chapter 04 fixes the protocol handling and chapter
//! 06 replaces the blocking accept loop with an event loop.

use std::io::{Read, Write};
use std::net::TcpListener;

fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind("0.0.0.0:1234")?;
    println!("listening on {}", listener.local_addr()?);

    for incoming in listener.incoming() {
        let mut stream = match incoming {
            Ok(stream) => stream,
            Err(err) => {
                eprintln!("accept() error: {err}");
                continue;
            }
        };

        let mut buf = [0u8; 64];
        let n = match stream.read(&mut buf) {
            Ok(0) => {
                eprintln!("client closed before sending anything");
                continue;
            }
            Ok(n) => n,
            Err(err) => {
                eprintln!("read() error: {err}");
                continue;
            }
        };

        println!("client says: {}", String::from_utf8_lossy(&buf[..n]));
        stream.write_all(b"world")?;
    }

    Ok(())
}
