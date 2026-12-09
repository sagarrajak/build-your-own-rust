//! A durable free list of pages.
//!
//! The list is a chain of pages. Each item is `(page_number, version)`. Pages
//! are appended at the tail and consumed at the head, so the list is FIFO and
//! ordered by version. A page can only be reused when every reader is at least
//! as new as the version that freed it.
//!
//! `max_seq` is a one-update fence: pages freed by the current update are not
//! reused by the same update, which keeps an abandoned transaction from
//! overwriting the old tree.

use std::sync::Arc;

use crate::btree::PageManager;
use crate::error::{Error, Result};
use crate::page::{PAGE_SIZE, Page, PageId};
use crate::pager::PageIo;

const NODE_HEADER: usize = 8;
const ITEM_SIZE: usize = 16;
pub const FREE_LIST_CAP: usize = (PAGE_SIZE - NODE_HEADER) / ITEM_SIZE;

#[derive(Clone, Debug)]
pub struct FreeList {
    pub head: PageId,
    pub head_seq: u64,
    pub tail: PageId,
    pub tail_seq: u64,
    pub version: u64,
    pub min_reader: u64,
    pub max_seq: u64,
    nodes: Vec<PageId>,
}

impl Default for FreeList {
    fn default() -> Self {
        Self {
            head: PageId::ZERO,
            head_seq: 0,
            tail: PageId::ZERO,
            tail_seq: 0,
            version: 0,
            min_reader: 0,
            max_seq: 0,
            nodes: Vec::new(),
        }
    }
}

impl FreeList {
    /// Create the first node. The list always has at least one node.
    pub fn init(io: &mut PageIo) -> Result<Self> {
        let id = io.append_page(Page::zeroed());
        Ok(Self {
            head: id,
            head_seq: 0,
            tail: id,
            tail_seq: 0,
            version: 0,
            min_reader: 0,
            max_seq: 0,
            nodes: vec![id],
        })
    }

    pub fn load(
        io: &PageIo,
        head: PageId,
        head_seq: u64,
        tail: PageId,
        tail_seq: u64,
        version: u64,
    ) -> Result<Self> {
        if head == PageId::ZERO || tail == PageId::ZERO {
            return Err(Error::Corrupted("free list has a zero page pointer"));
        }
        if head_seq > tail_seq {
            return Err(Error::Corrupted("free list head is after tail"));
        }
        let mut nodes = Vec::new();
        let mut id = head;
        for _ in 0..1_000_000 {
            nodes.push(id);
            if id == tail {
                break;
            }
            let page = io.get(id)?;
            let next = read_u64(page.as_bytes(), 0);
            if next == 0 {
                return Err(Error::Corrupted("free list chain ends before the tail"));
            }
            id = PageId(next);
        }
        Ok(Self {
            head,
            head_seq,
            tail,
            tail_seq,
            version,
            min_reader: version,
            max_seq: tail_seq,
            nodes,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.head_seq == self.tail_seq
    }

    pub fn set_fence(&mut self) {
        self.max_seq = self.tail_seq;
    }

    /// Pop the oldest reusable page.
    pub fn pop(&mut self, io: &mut PageIo) -> Result<Option<PageId>> {
        let limit = self.max_seq.min(self.tail_seq);
        if self.head_seq >= limit {
            return Ok(None);
        }
        let head_page = io.get(self.head)?;
        let index = (self.head_seq % FREE_LIST_CAP as u64) as usize;
        let pos = NODE_HEADER + index * ITEM_SIZE;
        let page = read_u64(head_page.as_bytes(), pos);
        let version = read_u64(head_page.as_bytes(), pos + 8);

        if version > self.min_reader {
            return Ok(None);
        }

        self.head_seq += 1;
        if self.head_seq.is_multiple_of(FREE_LIST_CAP as u64)
            && self.head_seq < self.tail_seq
            && self.head != self.tail
        {
            let old_head = self.head;
            let next = read_u64(head_page.as_bytes(), 0);
            if next == 0 {
                return Err(Error::Corrupted("free list node has no next"));
            }
            self.head = PageId(next);
            self.nodes.remove(0);
            // The emptied node is itself reusable.
            self.push(io, old_head, self.version)?;
        }
        Ok(Some(PageId(page)))
    }

    /// Append a free page to the newest end of the list.
    pub fn push(&mut self, io: &mut PageIo, page: PageId, version: u64) -> Result<()> {
        if self.tail == PageId::ZERO {
            return Err(Error::Corrupted("free list is not initialized"));
        }

        if self.tail_seq.is_multiple_of(FREE_LIST_CAP as u64) && self.tail_seq > 0 {
            let old_tail = self.tail;
            let new_tail = io.append_page(Page::zeroed());
            if self.head == old_tail && self.head_seq == self.tail_seq {
                // The only node is full and empty. Move both ends to the new
                // node and recycle the old node as the first item.
                self.head = new_tail;
                self.tail = new_tail;
                self.nodes = vec![new_tail];
                write_item(io, new_tail, 0, old_tail, version)?;
                self.tail_seq += 1;
            } else {
                let old_page = io.get(old_tail)?;
                let next = read_u64(old_page.as_bytes(), 0);
                debug_assert_eq!(next, 0);
                io.update_page(old_tail, |page| write_u64(page, 0, new_tail.0))?;
                self.tail = new_tail;
                self.nodes.push(new_tail);
            }
        }

        let index = (self.tail_seq % FREE_LIST_CAP as u64) as usize;
        io.update_page(self.tail, |node| {
            let pos = NODE_HEADER + index * ITEM_SIZE;
            write_u64(node, pos, page.0);
            write_u64(node, pos + 8, version);
        })?;
        self.tail_seq += 1;
        Ok(())
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
}

fn write_item(
    io: &mut PageIo,
    node: PageId,
    index: usize,
    page: PageId,
    version: u64,
) -> Result<()> {
    io.update_page(node, |buf| {
        let pos = NODE_HEADER + index * ITEM_SIZE;
        write_u64(buf, pos, page.0);
        write_u64(buf, pos + 8, version);
    })
}

fn read_u64(page: &[u8], pos: usize) -> u64 {
    u64::from_le_bytes(page[pos..pos + 8].try_into().expect("8 bytes"))
}

fn write_u64(page: &mut Page, pos: usize, value: u64) {
    page.as_mut_bytes()[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
}

pub fn free_node_next(page: &Arc<Page>) -> PageId {
    PageId(read_u64(page.as_bytes(), 0))
}
