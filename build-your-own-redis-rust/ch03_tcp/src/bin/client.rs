//! Chapter 03: the matching TCP client.

use std::io::{Read, Write};
use std::net::TcpStream;

fn main() -> std::io::Result<()> {
    let mut stream = TcpStream::connect("127.0.0.1:1234")?;
    stream.write_all(b"hello")?;

    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf)?;
    println!("server says: {}", String::from_utf8_lossy(&buf[..n]));

    Ok(())
}
