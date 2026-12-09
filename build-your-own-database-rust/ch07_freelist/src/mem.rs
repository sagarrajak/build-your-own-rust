//! In-memory page manager used by the B+tree chapters.
//!
//! Pages are never reused here, so a freed page stays gone. That keeps the
//! in-memory tests honest about which pages the tree still references; the
//! durable chapters replace this with a free list.

use std::collections::HashMap;
use std::sync::Arc;

use crate::btree::PageManager;
use crate::error::{Error, Result};
use crate::page::{Page, PageId};

pub struct MemPager {
    pages: HashMap<PageId, Arc<Page>>,
    next: u64,
}

impl Default for MemPager {
    fn default() -> Self {
        Self::new()
    }
}

impl MemPager {
    pub fn new() -> Self {
        Self {
            pages: HashMap::new(),
            // Page 0 is reserved for the meta page in the durable chapters.
            // Reserving it here keeps page numbers comparable across chapters.
            next: 1,
        }
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

impl PageManager for MemPager {
    fn get(&self, id: PageId) -> Result<Arc<Page>> {
        self.pages.get(&id).cloned().ok_or(Error::BadPage(id))
    }

    fn alloc(&mut self, page: Page) -> Result<PageId> {
        let id = PageId(self.next);
        self.next += 1;
        self.pages.insert(id, Arc::new(page));
        Ok(id)
    }

    fn free(&mut self, id: PageId) -> Result<()> {
        self.pages.remove(&id).map(|_| ()).ok_or(Error::BadPage(id))
    }
}
