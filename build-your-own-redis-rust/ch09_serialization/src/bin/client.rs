use ch09_serialization::client::query;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let addr = args
        .first()
        .cloned()
        .unwrap_or_else(|| "127.0.0.1:1234".to_string());
    let mut stream = std::net::TcpStream::connect(&addr)?;
    stream.set_nodelay(true)?;

    if args.len() > 1 {
        let cmd: Vec<&[u8]> = args[1..].iter().map(|arg| arg.as_bytes()).collect();
        println!("{}", query(&mut stream, &cmd)?);
        return Ok(());
    }

    for cmd in [
        vec![b"set".as_slice(), b"foo", b"bar"],
        vec![b"get".as_slice(), b"foo"],
        vec![b"keys".as_slice()],
        vec![b"dbsize".as_slice()],
        vec![b"del".as_slice(), b"foo"],
    ] {
        println!("{}", query(&mut stream, &cmd)?);
    }

    Ok(())
}
