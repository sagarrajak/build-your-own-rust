//! Rows, column values, and the order-preserving key encoding.
//!
//! Integers are stored as sign-flipped big-endian values. Strings are
//! null-terminated with 0x00/0x01 escaped, and a leading 0xfe prefixes a
//! string whose first byte is 0xfe or 0xff. The result is a byte string whose
//! lexicographic order is the logical order of the values.

use crate::error::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColumnType {
    Int64,
    Bytes,
}

impl ColumnType {
    pub fn name(self) -> &'static str {
        match self {
            ColumnType::Int64 => "int64",
            ColumnType::Bytes => "bytes",
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            ColumnType::Int64 => 1,
            ColumnType::Bytes => 2,
        }
    }

    pub fn from_u8(value: u8) -> Result<Self> {
        match value {
            1 => Ok(ColumnType::Int64),
            2 => Ok(ColumnType::Bytes),
            _ => Err(Error::Corrupted("unknown column type")),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Value {
    Int64(i64),
    Bytes(Vec<u8>),
}

impl Value {
    pub fn matches(&self, ty: ColumnType) -> bool {
        matches!(
            (self, ty),
            (Value::Int64(_), ColumnType::Int64) | (Value::Bytes(_), ColumnType::Bytes)
        )
    }

    pub fn as_int64(&self) -> Option<i64> {
        match self {
            Value::Int64(value) => Some(*value),
            Value::Bytes(_) => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(value) => Some(value),
            Value::Int64(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub cols: Vec<String>,
    pub vals: Vec<Value>,
}

impl Record {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_int64(&mut self, col: impl Into<String>, val: i64) -> &mut Self {
        self.cols.push(col.into());
        self.vals.push(Value::Int64(val));
        self
    }

    pub fn add_bytes(&mut self, col: impl Into<String>, val: impl Into<Vec<u8>>) -> &mut Self {
        self.cols.push(col.into());
        self.vals.push(Value::Bytes(val.into()));
        self
    }

    pub fn get(&self, col: &str) -> Option<&Value> {
        self.cols
            .iter()
            .position(|name| name == col)
            .map(|idx| &self.vals[idx])
    }

    pub fn push(&mut self, col: impl Into<String>, val: Value) {
        self.cols.push(col.into());
        self.vals.push(val);
    }
}

pub fn encode_values(out: &mut Vec<u8>, vals: &[Value]) {
    for val in vals {
        match val {
            Value::Int64(value) => {
                let flipped = (*value as u64) ^ (1u64 << 63);
                out.extend_from_slice(&flipped.to_be_bytes());
            }
            Value::Bytes(value) => escape_string(out, value),
        }
    }
}

pub fn decode_values(data: &[u8], types: &[ColumnType]) -> Result<Vec<Value>> {
    let mut out = Vec::with_capacity(types.len());
    let mut pos = 0usize;
    for ty in types {
        match ty {
            ColumnType::Int64 => {
                if pos + 8 > data.len() {
                    return Err(Error::Corrupted("int64 value is truncated"));
                }
                let flipped = u64::from_be_bytes(data[pos..pos + 8].try_into().expect("8 bytes"));
                out.push(Value::Int64((flipped ^ (1u64 << 63)) as i64));
                pos += 8;
            }
            ColumnType::Bytes => {
                let (value, used) = decode_string(&data[pos..])?;
                out.push(Value::Bytes(value));
                pos += used;
            }
        }
    }
    Ok(out)
}

pub fn encode_key(prefix: u32, vals: &[Value]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + vals.len() * 8);
    out.extend_from_slice(&prefix.to_be_bytes());
    encode_values(&mut out, vals);
    out
}

pub fn decode_key_values(key: &[u8], types: &[ColumnType]) -> Result<Vec<Value>> {
    if key.len() < 4 {
        return Err(Error::Corrupted("key is missing its table prefix"));
    }
    decode_values(&key[4..], types)
}

pub fn escape_string(out: &mut Vec<u8>, input: &[u8]) {
    let mut rest = input;
    if let Some((&first, tail)) = input.split_first()
        && first >= 0xfe
    {
        out.push(0xfe);
        out.push(first);
        rest = tail;
    }
    for &byte in rest {
        match byte {
            0 => out.extend_from_slice(&[0x01, 0x01]),
            1 => out.extend_from_slice(&[0x01, 0x02]),
            _ => out.push(byte),
        }
    }
    out.push(0);
}

pub fn decode_string(data: &[u8]) -> Result<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    if data.first() == Some(&0xfe) {
        if data.len() < 2 {
            return Err(Error::Corrupted("string escape is truncated"));
        }
        out.push(data[1]);
        pos = 2;
    }
    while pos < data.len() {
        match data[pos] {
            0 => return Ok((out, pos + 1)),
            0x01 => {
                if pos + 1 >= data.len() {
                    return Err(Error::Corrupted("string escape is truncated"));
                }
                match data[pos + 1] {
                    0x01 => out.push(0),
                    0x02 => out.push(1),
                    _ => return Err(Error::Corrupted("bad string escape")),
                }
                pos += 2;
            }
            byte => {
                out.push(byte);
                pos += 1;
            }
        }
    }
    Err(Error::Corrupted("string is missing its terminator"))
}

/// Encode a value that is larger than every real value of the same type.
/// Used to build the upper bound of a partial-key range.
pub fn encode_max(out: &mut Vec<u8>, ty: ColumnType) {
    match ty {
        ColumnType::Int64 => out.extend_from_slice(&[0xff; 8]),
        ColumnType::Bytes => out.push(0xff),
    }
}
