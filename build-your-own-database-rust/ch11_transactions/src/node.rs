//! B+tree node encoding and decoding.
//!
//! This is the Rust equivalent of the book's `BNode []byte`: reads are
//! zero-copy views over a page, and writes go through a small builder that
//! knows the final key count up front.
//!
//! Page layout:
//!
//! ```text
//! | type | nkeys | pointers | offsets | key-values | unused |
//! |  2B  |  2B   | nkeys*8B | nkeys*2B|    ...     |        |
//! ```
//!
//! `offsets[i]` is the end of the i-th key/value pair relative to the start
//! of the key/value area. The start of pair 0 is therefore offset 0, and the
//! start of pair i is `offsets[i - 1]`.

use crate::error::{Error, Result};
use crate::page::PAGE_SIZE;

pub const HEADER: usize = 4;
pub const PTR_SIZE: usize = 8;
pub const OFFSET_SIZE: usize = 2;
pub const KV_HEADER: usize = 4;
pub const SCRATCH_SIZE: usize = 2 * PAGE_SIZE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeType {
    Internal = 1,
    Leaf = 2,
}

impl NodeType {
    pub fn from_u16(value: u16) -> Result<Self> {
        match value {
            1 => Ok(NodeType::Internal),
            2 => Ok(NodeType::Leaf),
            _ => Err(Error::Corrupted("unknown node type")),
        }
    }
}

#[derive(Clone, Copy)]
pub struct NodeRef<'a> {
    buf: &'a [u8],
}

impl<'a> NodeRef<'a> {
    pub fn parse(buf: &'a [u8]) -> Result<Self> {
        if buf.len() < HEADER {
            return Err(Error::Corrupted("node header is truncated"));
        }
        let kind = NodeType::from_u16(read_u16(buf, 0))?;
        let nkeys = read_u16(buf, 2) as usize;
        let header = node_header(nkeys)?;
        if header > buf.len() {
            return Err(Error::Corrupted("node header does not fit"));
        }

        let mut prev = 0usize;
        for i in 0..nkeys {
            let end_off = read_u16(buf, HEADER + PTR_SIZE * nkeys + OFFSET_SIZE * i) as usize;
            if end_off < prev || header + end_off > buf.len() {
                return Err(Error::Corrupted("node offset is out of range"));
            }
            let pos = header + prev;
            if pos + KV_HEADER > buf.len() {
                return Err(Error::Corrupted("node key/value is truncated"));
            }
            let klen = read_u16(buf, pos) as usize;
            let vlen = read_u16(buf, pos + 2) as usize;
            let end = pos + KV_HEADER + klen + vlen;
            if end != header + end_off {
                return Err(Error::Corrupted("node offset does not match key/value"));
            }
            prev = end_off;
        }

        let _ = kind;
        Ok(Self { buf })
    }

    pub fn kind(&self) -> NodeType {
        NodeType::from_u16(read_u16(self.buf, 0)).expect("validated node type")
    }

    pub fn nkeys(&self) -> usize {
        read_u16(self.buf, 2) as usize
    }

    pub fn ptr(&self, idx: usize) -> u64 {
        assert!(idx < self.nkeys());
        read_u64(self.buf, HEADER + PTR_SIZE * idx)
    }

    pub fn key(&self, idx: usize) -> &'a [u8] {
        let pos = self.kv_pos(idx);
        let klen = read_u16(self.buf, pos) as usize;
        &self.buf[pos + KV_HEADER..pos + KV_HEADER + klen]
    }

    pub fn val(&self, idx: usize) -> &'a [u8] {
        let pos = self.kv_pos(idx);
        let klen = read_u16(self.buf, pos) as usize;
        let vlen = read_u16(self.buf, pos + 2) as usize;
        &self.buf[pos + KV_HEADER + klen..pos + KV_HEADER + klen + vlen]
    }

    pub fn nbytes(&self) -> usize {
        self.kv_base() + self.offset(self.nkeys())
    }

    pub fn as_bytes(&self) -> &'a [u8] {
        self.buf
    }

    /// Find the last key that is less than or equal to `key`.
    ///
    /// The tree keeps a sentinel empty key in the root, so a valid node always
    /// has a position to return.
    pub fn search_le(&self, key: &[u8]) -> usize {
        let mut lo = 0usize;
        let mut hi = self.nkeys();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.key(mid) <= key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.saturating_sub(1)
    }

    fn kv_base(&self) -> usize {
        node_header(self.nkeys()).expect("validated node")
    }

    fn offset(&self, idx: usize) -> usize {
        if idx == 0 {
            return 0;
        }
        read_u16(
            self.buf,
            HEADER + PTR_SIZE * self.nkeys() + OFFSET_SIZE * (idx - 1),
        ) as usize
    }

    fn kv_pos(&self, idx: usize) -> usize {
        assert!(idx < self.nkeys());
        self.kv_base() + self.offset(idx)
    }
}

/// Build one node in a scratch buffer that may be larger than a page.
pub struct NodeBuilder {
    buf: Vec<u8>,
    kind: NodeType,
    nkeys: usize,
    count: usize,
    kv_base: usize,
    kv_end: usize,
}

impl NodeBuilder {
    pub fn new(kind: NodeType, nkeys: usize) -> Result<Self> {
        let header = node_header(nkeys)?;
        if header > SCRATCH_SIZE {
            return Err(Error::Corrupted("too many keys in a node"));
        }
        let mut buf = vec![0u8; SCRATCH_SIZE];
        write_u16(&mut buf, 0, kind as u16);
        write_u16(&mut buf, 2, nkeys as u16);
        Ok(Self {
            buf,
            kind,
            nkeys,
            count: 0,
            kv_base: header,
            kv_end: 0,
        })
    }

    pub fn kind(&self) -> NodeType {
        self.kind
    }

    pub fn push(&mut self, ptr: u64, key: &[u8], val: &[u8]) -> Result<()> {
        if self.count >= self.nkeys {
            return Err(Error::Corrupted("too many keys appended to a node"));
        }
        if key.len() > u16::MAX as usize || val.len() > u16::MAX as usize {
            return Err(Error::Corrupted("key or value is too large for the format"));
        }
        let pos = self.kv_base + self.kv_end;
        let end = pos + KV_HEADER + key.len() + val.len();
        if end > SCRATCH_SIZE {
            return Err(Error::PageFull {
                needed: end,
                page: SCRATCH_SIZE,
            });
        }

        write_u64(&mut self.buf, HEADER + PTR_SIZE * self.count, ptr);
        write_u16(&mut self.buf, pos, key.len() as u16);
        write_u16(&mut self.buf, pos + 2, val.len() as u16);
        self.buf[pos + KV_HEADER..pos + KV_HEADER + key.len()].copy_from_slice(key);
        self.buf[pos + KV_HEADER + key.len()..end].copy_from_slice(val);
        write_u16(
            &mut self.buf,
            HEADER + PTR_SIZE * self.nkeys + OFFSET_SIZE * self.count,
            self.kv_end as u16 + KV_HEADER as u16 + key.len() as u16 + val.len() as u16,
        );

        self.kv_end += KV_HEADER + key.len() + val.len();
        self.count += 1;
        Ok(())
    }

    pub fn push_range(&mut self, old: &NodeRef, start: usize, n: usize) -> Result<()> {
        for i in start..start + n {
            self.push(old.ptr(i), old.key(i), old.val(i))?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        assert_eq!(self.count, self.nkeys);
        self.buf.truncate(self.kv_base + self.kv_end);
        self.buf
    }
}

pub fn node_header(nkeys: usize) -> Result<usize> {
    let arrays = nkeys
        .checked_mul(PTR_SIZE + OFFSET_SIZE)
        .ok_or(Error::Corrupted("node key count overflow"))?;
    HEADER
        .checked_add(arrays)
        .ok_or(Error::Corrupted("node header overflow"))
}

/// Copy `n` keys from `old` starting at `start` into a fresh node.
pub fn encode_range(old: &NodeRef, start: usize, n: usize, kind: NodeType) -> Result<Vec<u8>> {
    let mut builder = NodeBuilder::new(kind, n)?;
    builder.push_range(old, start, n)?;
    Ok(builder.finish())
}

/// Split an oversized node into 1, 2, or 3 pages, balancing bytes.
pub fn split3(old: &NodeRef) -> Result<Vec<Vec<u8>>> {
    if old.nbytes() <= PAGE_SIZE {
        return Ok(vec![old.as_bytes().to_vec()]);
    }

    let (left, right) = split2(old)?;
    if left.len() <= PAGE_SIZE {
        return Ok(vec![left, right]);
    }

    let left_node = NodeRef::parse(&left)?;
    let (leftleft, middle) = split2(&left_node)?;
    if leftleft.len() > PAGE_SIZE || middle.len() > PAGE_SIZE || right.len() > PAGE_SIZE {
        return Err(Error::Corrupted("split produced an oversized page"));
    }
    Ok(vec![leftleft, middle, right])
}

/// Split into two nodes. The left half may still be oversized.
fn split2(old: &NodeRef) -> Result<(Vec<u8>, Vec<u8>)> {
    let nkeys = old.nkeys();
    if nkeys < 2 {
        return Err(Error::Corrupted(
            "cannot split a node with fewer than 2 keys",
        ));
    }

    let mut nleft = nkeys / 2;
    while nleft >= 1 && left_bytes(old, nleft) > PAGE_SIZE {
        nleft -= 1;
    }
    if nleft == 0 {
        return Err(Error::Corrupted("cannot fit the left half of a split"));
    }

    while right_bytes(old, nleft) > PAGE_SIZE {
        nleft += 1;
        if nleft >= nkeys {
            return Err(Error::Corrupted("cannot fit the right half of a split"));
        }
    }

    let nright = nkeys - nleft;
    let left = encode_range(old, 0, nleft, old.kind())?;
    let right = encode_range(old, nleft, nright, old.kind())?;
    Ok((left, right))
}

fn left_bytes(old: &NodeRef, nleft: usize) -> usize {
    let header = node_header(nleft).expect("bounded key count");
    header + old.offset(nleft)
}

fn right_bytes(old: &NodeRef, nleft: usize) -> usize {
    let left = left_bytes(old, nleft);
    old.nbytes() - left + HEADER
}

fn read_u16(buf: &[u8], pos: usize) -> u16 {
    u16::from_le_bytes([buf[pos], buf[pos + 1]])
}

fn read_u64(buf: &[u8], pos: usize) -> u64 {
    u64::from_le_bytes([
        buf[pos],
        buf[pos + 1],
        buf[pos + 2],
        buf[pos + 3],
        buf[pos + 4],
        buf[pos + 5],
        buf[pos + 6],
        buf[pos + 7],
    ])
}

fn write_u16(buf: &mut [u8], pos: usize, value: u16) {
    buf[pos..pos + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(buf: &mut [u8], pos: usize, value: u64) {
    buf[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
}
