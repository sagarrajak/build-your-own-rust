//! Chapter 04: a length-prefixed request/response protocol.
//!
//! Wire format for both requests and responses:
//!
//! ```text
//! +--------+------------------+
//! | len:u32| payload (len B)  |
//! +--------+------------------+
//! ```
//!
//! `len` is little-endian. This is deliberately *not* the Redis protocol;
//! it is the small protocol the book uses to teach stream framing.

use std::io::{self, ErrorKind, Read, Write};

/// Maximum payload accepted by this chapter.
pub const MAX_MSG: usize = 4096;

/// Read exactly `buf.len()` bytes, or return an error on EOF.
///
/// A TCP `read()` may return fewer bytes than requested even when no error
/// occurred. `read_exact` does this loop internally; this version spells it
/// out so the chapter's point is visible.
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

/// Write all bytes. `Write::write_all` already handles partial writes.
pub fn write_all<W: Write>(writer: &mut W, buf: &[u8]) -> io::Result<()> {
    writer.write_all(buf)
}

/// Read one length-prefixed message.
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

/// Serialize one length-prefixed message and write it.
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
    fn round_trip_one_message() {
        let mut wire = Vec::new();
        write_message(&mut wire, b"hello").unwrap();
        assert_eq!(&wire, b"\x05\x00\x00\x00hello");

        let mut cursor = wire.as_slice();
        assert_eq!(read_message(&mut cursor).unwrap(), b"hello");
        assert!(cursor.is_empty());
    }

    #[test]
    fn round_trip_empty_message() {
        let mut wire = Vec::new();
        write_message(&mut wire, b"").unwrap();
        let mut cursor = wire.as_slice();
        assert_eq!(read_message(&mut cursor).unwrap(), b"");
    }

    #[test]
    fn rejects_oversized_header() {
        let wire = ((MAX_MSG as u32) + 1).to_le_bytes();
        let err = read_message(&mut wire.as_slice()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn reports_eof_mid_header() {
        let err = read_message(&mut &b"\x05\x00"[..]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UnexpectedEof);
    }
}
