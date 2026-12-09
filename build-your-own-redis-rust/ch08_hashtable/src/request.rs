//! Request parsing and the small status/data response used in chapters 07-08.
//!
//! Request payload:
//!
//! ```text
//! nstr:u32 | len:u32 | bytes | len:u32 | bytes | ...
//! ```
//!
//! Response payload:
//!
//! ```text
//! status:u32 | data (rest of payload)
//! ```

use crate::protocol::MAX_MSG;

pub const MAX_ARGS: usize = 1024;

pub const RES_OK: u32 = 0;
pub const RES_NX: u32 = 1;
pub const RES_ERR: u32 = 2;

#[derive(Debug, Clone, Copy)]
pub struct ProtocolError(pub &'static str);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u32,
    pub data: Vec<u8>,
}

impl Response {
    pub fn ok() -> Self {
        Self {
            status: RES_OK,
            data: Vec::new(),
        }
    }

    pub fn ok_with(data: impl Into<Vec<u8>>) -> Self {
        Self {
            status: RES_OK,
            data: data.into(),
        }
    }

    pub fn not_found() -> Self {
        Self {
            status: RES_NX,
            data: Vec::new(),
        }
    }

    pub fn error() -> Self {
        Self {
            status: RES_ERR,
            data: Vec::new(),
        }
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.data.len())
            .ok_or(ProtocolError("truncated request"))?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32, ProtocolError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }
}

pub fn parse_request(payload: &[u8]) -> Result<Vec<Vec<u8>>, ProtocolError> {
    let mut cur = Cursor::new(payload);

    let nstr = cur.u32()? as usize;
    if nstr > MAX_ARGS {
        return Err(ProtocolError("too many arguments"));
    }

    let mut args = Vec::with_capacity(nstr);
    for _ in 0..nstr {
        let len = cur.u32()? as usize;
        if len > MAX_MSG {
            return Err(ProtocolError("argument too long"));
        }
        args.push(cur.take(len)?.to_vec());
    }

    if cur.remaining() != 0 {
        return Err(ProtocolError("trailing garbage"));
    }
    Ok(args)
}

pub fn encode_request(args: &[&[u8]]) -> Vec<u8> {
    let capacity = 4 + args.iter().map(|arg| 4 + arg.len()).sum::<usize>();
    let mut out = Vec::with_capacity(capacity);
    out.extend_from_slice(&(args.len() as u32).to_le_bytes());
    for arg in args {
        out.extend_from_slice(&(arg.len() as u32).to_le_bytes());
        out.extend_from_slice(arg);
    }
    out
}

pub fn encode_response(resp: &Response) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + resp.data.len());
    out.extend_from_slice(&resp.status.to_le_bytes());
    out.extend_from_slice(&resp.data);
    out
}

pub fn parse_response(payload: &[u8]) -> Result<Response, ProtocolError> {
    if payload.len() < 4 {
        return Err(ProtocolError("response shorter than status"));
    }
    let status = u32::from_le_bytes(payload[..4].try_into().unwrap());
    Ok(Response {
        status,
        data: payload[4..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        let payload = encode_request(&[b"set", b"foo", b"bar"]);
        let args = parse_request(&payload).unwrap();
        assert_eq!(
            args,
            vec![b"set".to_vec(), b"foo".to_vec(), b"bar".to_vec()]
        );
    }

    #[test]
    fn empty_request_is_valid() {
        let payload = encode_request(&[]);
        assert!(parse_request(&payload).unwrap().is_empty());
    }

    #[test]
    fn rejects_trailing_garbage() {
        let mut payload = encode_request(&[b"get", b"foo"]);
        payload.push(0);
        assert!(parse_request(&payload).is_err());
    }

    #[test]
    fn rejects_too_many_arguments() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&((MAX_ARGS as u32) + 1).to_le_bytes());
        assert!(parse_request(&payload).is_err());
    }

    #[test]
    fn response_round_trip() {
        let resp = Response::ok_with(b"bar");
        let payload = encode_response(&resp);
        assert_eq!(parse_response(&payload).unwrap(), resp);
    }
}
