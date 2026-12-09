//! Blocking client used by the binaries and the integration tests.

use std::io;
use std::net::TcpStream;

use crate::protocol::{read_message, write_message};
use crate::request::encode_request;
use crate::value::Value;

pub fn query(stream: &mut TcpStream, args: &[&[u8]]) -> io::Result<Value> {
    let payload = encode_request(args);
    write_message(stream, &payload)?;
    let reply = read_message(stream)?;
    Value::decode(&reply).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.0))
}
