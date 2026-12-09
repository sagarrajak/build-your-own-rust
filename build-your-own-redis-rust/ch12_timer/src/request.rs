//! Request parsing. Responses are now `Value`s from chapter 09's TLV format.

use crate::protocol::MAX_MSG;

pub const MAX_ARGS: usize = 1024;

#[derive(Debug, Clone, Copy)]
pub struct ProtocolError(pub &'static str);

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
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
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
}
