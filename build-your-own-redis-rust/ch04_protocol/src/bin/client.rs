use std::net::TcpStream;

use ch04_protocol::{read_message, write_message};

fn main() -> std::io::Result<()> {
    let mut stream = TcpStream::connect("127.0.0.1:1234")?;

    for request in [b"hello1".as_slice(), b"hello2".as_slice()] {
        write_message(&mut stream, request)?;
        let reply = read_message(&mut stream)?;
        println!("server says: {}", String::from_utf8_lossy(&reply));
    }

    Ok(())
}
