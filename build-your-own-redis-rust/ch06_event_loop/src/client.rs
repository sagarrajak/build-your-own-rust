//! Blocking client used by the binaries and the integration tests.

use std::io;
use std::net::TcpStream;

use crate::protocol::{read_message, write_message};

pub fn query(stream: &mut TcpStream, payload: &[u8]) -> io::Result<Vec<u8>> {
    write_message(stream, payload)?;
    read_message(stream)
}
