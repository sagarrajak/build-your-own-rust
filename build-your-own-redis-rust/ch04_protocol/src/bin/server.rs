use std::io::ErrorKind;
use std::net::TcpListener;

use ch04_protocol::{read_message, write_message};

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

        // Serve one connection at a time, but handle many requests on it.
        loop {
            match read_message(&mut stream) {
                Ok(request) => {
                    println!("client says: {}", String::from_utf8_lossy(&request));
                    write_message(&mut stream, b"world")?;
                }
                Err(err) if err.kind() == ErrorKind::UnexpectedEof => {
                    println!("EOF");
                    break;
                }
                Err(err) => {
                    eprintln!("read() error: {err}");
                    break;
                }
            }
        }
    }

    Ok(())
}
