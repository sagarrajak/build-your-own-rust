//! Fixed-size pages and page numbers.
//!
//! A page is the unit of disk IO and of the free list. Keeping it a single
//! heap allocation means a page can be moved by moving a pointer, and an
//! `Arc<Page>` can be shared by the cache, the tree, and any iterators that
//! still need it.

use crate::error::{Error, Result};

pub const PAGE_SIZE: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct PageId(pub u64);

impl PageId {
    pub const ZERO: PageId = PageId(0);
}

#[derive(Clone, PartialEq, Eq)]
pub struct Page([u8; PAGE_SIZE]);

impl Page {
    pub fn zeroed() -> Self {
        Self([0; PAGE_SIZE])
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > PAGE_SIZE {
            return Err(Error::PageFull {
                needed: bytes.len(),
                page: PAGE_SIZE,
            });
        }
        let mut page = Self::zeroed();
        page.0[..bytes.len()].copy_from_slice(bytes);
        Ok(page)
    }

    pub fn as_bytes(&self) -> &[u8; PAGE_SIZE] {
        &self.0
    }

    pub fn as_mut_bytes(&mut self) -> &mut [u8; PAGE_SIZE] {
        &mut self.0
    }
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("first_bytes", &self.0[..16].to_vec())
            .finish()
    }
}
