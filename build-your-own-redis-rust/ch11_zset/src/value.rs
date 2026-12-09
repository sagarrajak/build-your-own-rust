//! Chapter 09: a tiny Tag-Length-Value serialization format.

pub const TAG_NIL: u8 = 0;
pub const TAG_ERR: u8 = 1;
pub const TAG_STR: u8 = 2;
pub const TAG_INT: u8 = 3;
pub const TAG_DBL: u8 = 4;
pub const TAG_ARR: u8 = 5;

pub const ERR_UNKNOWN: u32 = 1;
pub const ERR_TOO_BIG: u32 = 2;
pub const ERR_BAD_ARG: u32 = 3;
pub const ERR_WRONGTYPE: u32 = 4;

const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Err { code: u32, msg: String },
    Str(Vec<u8>),
    Int(i64),
    Dbl(f64),
    Arr(Vec<Value>),
}

impl Value {
    pub fn error(code: u32, msg: impl Into<String>) -> Self {
        Self::Err {
            code,
            msg: msg.into(),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Self::Nil => out.push(TAG_NIL),
            Self::Err { code, msg } => {
                out.push(TAG_ERR);
                out.extend_from_slice(&code.to_le_bytes());
                push_bytes(out, msg.as_bytes());
            }
            Self::Str(value) => {
                out.push(TAG_STR);
                push_bytes(out, value);
            }
            Self::Int(value) => {
                out.push(TAG_INT);
                out.extend_from_slice(&value.to_le_bytes());
            }
            Self::Dbl(value) => {
                out.push(TAG_DBL);
                out.extend_from_slice(&value.to_bits().to_le_bytes());
            }
            Self::Arr(items) => {
                out.push(TAG_ARR);
                out.extend_from_slice(&(items.len() as u32).to_le_bytes());
                for item in items {
                    item.encode_into(out);
                }
            }
        }
    }

    pub fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut cur = Cursor::new(payload);
        let value = decode_value(&mut cur, 0)?;
        if cur.remaining() != 0 {
            return Err(DecodeError("trailing bytes after value"));
        }
        Ok(value)
    }
}

fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

#[derive(Debug, Clone, Copy)]
pub struct DecodeError(pub &'static str);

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

    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.data.len())
            .ok_or(DecodeError("truncated value"))?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn string(&mut self) -> Result<String, DecodeError> {
        let len = self.u32()? as usize;
        String::from_utf8(self.take(len)?.to_vec())
            .map_err(|_| DecodeError("error message is not UTF-8"))
    }
}

fn decode_value(cur: &mut Cursor<'_>, depth: usize) -> Result<Value, DecodeError> {
    if depth > MAX_DEPTH {
        return Err(DecodeError("value nesting too deep"));
    }

    match cur.u8()? {
        TAG_NIL => Ok(Value::Nil),
        TAG_ERR => {
            let code = cur.u32()?;
            let msg = cur.string()?;
            Ok(Value::Err { code, msg })
        }
        TAG_STR => {
            let len = cur.u32()? as usize;
            Ok(Value::Str(cur.take(len)?.to_vec()))
        }
        TAG_INT => Ok(Value::Int(cur.i64()?)),
        TAG_DBL => Ok(Value::Dbl(f64::from_bits(u64::from_le_bytes(
            cur.take(8)?.try_into().unwrap(),
        )))),
        TAG_ARR => {
            let count = cur.u32()? as usize;
            // Every element needs at least one tag byte, so this bound stops a
            // huge count from allocating before we have the bytes.
            if count > cur.remaining() {
                return Err(DecodeError("array count exceeds payload"));
            }
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                items.push(decode_value(cur, depth + 1)?);
            }
            Ok(Value::Arr(items))
        }
        _ => Err(DecodeError("unknown tag")),
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Nil => write!(f, "(nil)"),
            Self::Err { code, msg } => write!(f, "(error {code}) {msg}"),
            Self::Str(value) => write!(f, "{}", String::from_utf8_lossy(value)),
            Self::Int(value) => write!(f, "{value}"),
            Self::Dbl(value) => write!(f, "{value}"),
            Self::Arr(items) => {
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i != 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "]")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_type() {
        let values = vec![
            Value::Nil,
            Value::error(ERR_UNKNOWN, "nope"),
            Value::Str(b"hello\x00world".to_vec()),
            Value::Int(-42),
            Value::Dbl(3.5),
            Value::Arr(vec![
                Value::Int(1),
                Value::Str(b"two".to_vec()),
                Value::Arr(vec![Value::Nil, Value::Dbl(0.25)]),
            ]),
        ];

        for value in values {
            let encoded = value.encode();
            assert_eq!(Value::decode(&encoded).unwrap(), value);
        }
    }

    #[test]
    fn preserves_double_bits() {
        let value = Value::Dbl(0.1 + 0.2);
        let decoded = Value::decode(&value.encode()).unwrap();
        let Value::Dbl(decoded) = decoded else {
            panic!("expected double");
        };
        assert_eq!(decoded.to_bits(), (0.1 + 0.2f64).to_bits());
    }

    #[test]
    fn rejects_truncated_values() {
        let encoded = Value::Str(b"hello".to_vec()).encode();
        for len in 0..encoded.len() {
            assert!(Value::decode(&encoded[..len]).is_err(), "len={len}");
        }
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut encoded = Value::Int(1).encode();
        encoded.push(0);
        assert!(Value::decode(&encoded).is_err());
    }

    #[test]
    fn rejects_unknown_tag() {
        assert!(Value::decode(&[99]).is_err());
    }

    #[test]
    fn rejects_huge_array_count_without_payload() {
        let mut encoded = vec![TAG_ARR];
        encoded.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(Value::decode(&encoded).is_err());
    }
}
