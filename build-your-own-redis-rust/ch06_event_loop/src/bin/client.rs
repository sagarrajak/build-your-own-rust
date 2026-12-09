use std::net::TcpStream;

use ch06_event_loop::client::query;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1:1234".to_string());
    let messages: Vec<String> = {
        let rest: Vec<String> = args.collect();
        if rest.is_empty() {
            vec!["hello1".into(), "hello2".into(), "hello3".into()]
        } else {
            rest
        }
    };

    let mut stream = TcpStream::connect(&addr)?;
    stream.set_nodelay(true)?;
    for message in messages {
        let reply = query(&mut stream, message.as_bytes())?;
        println!("server says: {}", String::from_utf8_lossy(&reply));
    }

    Ok(())
}
