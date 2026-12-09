//! Framing helpers shared by the server, the client, and the tests.

use std::io::{self, ErrorKind, Read, Write};

/// Enough for the book's large-message pipeline test, small enough to keep a
/// malicious length from allocating gigabytes.
pub const MAX_MSG: usize = 32 << 20;

pub fn read_full<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<()> {
    let mut off = 0;
    while off < buf.len() {
        match reader.read(&mut buf[off..]) {
            Ok(0) => return Err(io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF")),
            Ok(n) => off += n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

/// Blocking, owned-message read used by clients and tests.
pub fn read_message<R: Read>(reader: &mut R) -> io::Result<Vec<u8>> {
    let mut header = [0u8; 4];
    read_full(reader, &mut header)?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_MSG {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("message too long: {len} > {MAX_MSG}"),
        ));
    }
    let mut payload = vec![0u8; len];
    read_full(reader, &mut payload)?;
    Ok(payload)
}

/// Blocking write of one framed message.
pub fn write_message<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_MSG {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("message too long: {} > {MAX_MSG}", payload.len()),
        ));
    }
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    writer.write_all(&frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut wire = Vec::new();
        write_message(&mut wire, b"hello").unwrap();
        assert_eq!(read_message(&mut wire.as_slice()).unwrap(), b"hello");
    }

    #[test]
    fn rejects_oversized_length() {
        let wire = ((MAX_MSG as u32) + 1).to_le_bytes();
        let err = read_message(&mut wire.as_slice()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }
}
