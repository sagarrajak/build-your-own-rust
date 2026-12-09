//! Page IO: cache, pending writes, and the append-only allocator.
//!
//! In this chapter every new page is appended. The free-list chapter replaces
//! `alloc`/`free` with a durable free list; the rest of this type survives.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::btree::PageManager;
use crate::cache::PageCache;
use crate::error::{Error, Result};
use crate::file::FileBackend;
use crate::page::{PAGE_SIZE, Page, PageId};

pub struct PageIo {
    file: Arc<dyn FileBackend>,
    cache: Mutex<PageCache>,
    pending: BTreeMap<PageId, Arc<Page>>,
    nappend: u64,
    flushed: u64,
}

impl PageIo {
    pub fn new(file: Arc<dyn FileBackend>, flushed: u64) -> Self {
        Self {
            file,
            cache: Mutex::new(PageCache::new(256)),
            pending: BTreeMap::new(),
            nappend: 0,
            flushed,
        }
    }

    pub fn file(&self) -> &Arc<dyn FileBackend> {
        &self.file
    }

    pub fn flushed(&self) -> u64 {
        self.flushed
    }

    pub fn pending_count(&self) -> u64 {
        self.nappend
    }

    pub fn page_count(&self) -> u64 {
        self.flushed + self.nappend
    }

    pub fn cache_len(&self) -> usize {
        self.cache.lock().unwrap().len()
    }

    pub fn read_meta(&self, buf: &mut [u8]) -> Result<()> {
        self.file.read_at(0, buf)?;
        Ok(())
    }

    pub fn write_meta(&self, buf: &[u8]) -> Result<()> {
        self.file.write_at(0, buf)?;
        Ok(())
    }

    pub fn write_pending(&self) -> Result<()> {
        for (id, page) in &self.pending {
            let offset = id.0 * PAGE_SIZE as u64;
            self.file.write_at(offset, page.as_bytes())?;
        }
        self.file.sync()?;
        Ok(())
    }

    pub fn finish_pending(&mut self) {
        let mut cache = self.cache.lock().unwrap();
        for (id, page) in std::mem::take(&mut self.pending) {
            cache.insert(id, page);
        }
        self.flushed += self.nappend;
        self.nappend = 0;
    }

    pub fn rollback(&mut self) {
        self.pending.clear();
        self.nappend = 0;
    }

    pub fn sync(&self) -> Result<()> {
        self.file.sync()?;
        Ok(())
    }

    fn read_page_file(&self, id: PageId) -> Result<Arc<Page>> {
        if id.0 >= self.flushed {
            return Err(Error::BadPage(id));
        }
        let mut page = Page::zeroed();
        let offset = id.0 * PAGE_SIZE as u64;
        self.file.read_at(offset, page.as_mut_bytes())?;
        Ok(Arc::new(page))
    }
}

impl PageManager for PageIo {
    fn get(&self, id: PageId) -> Result<Arc<Page>> {
        if let Some(page) = self.pending.get(&id) {
            return Ok(page.clone());
        }
        if let Some(page) = self.cache.lock().unwrap().get(id) {
            return Ok(page);
        }
        let page = self.read_page_file(id)?;
        self.cache.lock().unwrap().insert(id, page.clone());
        Ok(page)
    }

    fn alloc(&mut self, page: Page) -> Result<PageId> {
        let id = PageId(self.flushed + self.nappend);
        self.nappend += 1;
        self.pending.insert(id, Arc::new(page));
        Ok(id)
    }

    fn free(&mut self, _id: PageId) -> Result<()> {
        // Append-only chapter: old pages stay in the file.
        Ok(())
    }
}
