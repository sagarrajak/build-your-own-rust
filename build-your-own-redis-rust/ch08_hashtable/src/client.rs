//! Blocking client used by the binaries and the integration tests.

use std::io;
use std::net::TcpStream;

use crate::protocol::{read_message, write_message};
use crate::request::{Response, encode_request, parse_response};

pub fn query(stream: &mut TcpStream, args: &[&[u8]]) -> io::Result<Response> {
    let payload = encode_request(args);
    write_message(stream, &payload)?;
    let reply = read_message(stream)?;
    parse_response(&reply).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.0))
}
