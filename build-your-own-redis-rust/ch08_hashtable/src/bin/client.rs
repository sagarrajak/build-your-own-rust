use ch08_hashtable::client::query;
use ch08_hashtable::request::{RES_ERR, RES_NX, RES_OK};

fn print_reply(resp: &ch08_hashtable::request::Response) {
    let status = match resp.status {
        RES_OK => "OK",
        RES_NX => "NX",
        RES_ERR => "ERR",
        other => return println!("status={other} data={:?}", resp.data),
    };
    println!("{status:>3} data={:?}", String::from_utf8_lossy(&resp.data));
}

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
        print_reply(&query(&mut stream, &cmd)?);
        return Ok(());
    }

    for cmd in [
        vec![b"set".as_slice(), b"foo", b"bar"],
        vec![b"get".as_slice(), b"foo"],
        vec![b"del".as_slice(), b"foo"],
        vec![b"get".as_slice(), b"foo"],
    ] {
        print_reply(&query(&mut stream, &cmd)?);
    }

    Ok(())
}
