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
use crate::freelist::FreeList;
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

    pub fn append_page(&mut self, page: Page) -> PageId {
        let id = PageId(self.flushed + self.nappend);
        self.nappend += 1;
        self.pending.insert(id, Arc::new(page));
        id
    }

    pub fn stage_page(&mut self, id: PageId, page: Page) {
        self.pending.insert(id, Arc::new(page));
    }

    pub fn update_page(&mut self, id: PageId, f: impl FnOnce(&mut Page)) -> Result<()> {
        let mut page = (*self.get(id)?).clone();
        f(&mut page);
        self.pending.insert(id, Arc::new(page));
        Ok(())
    }

    pub fn read_page_file(&self, id: PageId) -> Result<Arc<Page>> {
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
        Ok(self.append_page(page))
    }

    fn free(&mut self, _id: PageId) -> Result<()> {
        // The simple KV chapter does not reuse pages.
        Ok(())
    }
}

/// The page manager used by the KV store.
///
/// It adds two things to `PageIo`: a free list and a per-update fence so pages
/// freed by the current update are not immediately reused.
pub struct Pager {
    pub io: PageIo,
    pub free: FreeList,
}

impl Pager {
    pub fn open_empty(file: Arc<dyn FileBackend>) -> Result<Self> {
        let mut io = PageIo::new(file, 1);
        let free = FreeList::init(&mut io)?;
        Ok(Self { io, free })
    }

    pub fn load(file: Arc<dyn FileBackend>, flushed: u64, free: FreeList) -> Self {
        Self {
            io: PageIo::new(file, flushed),
            free,
        }
    }

    pub fn begin(&mut self) {
        self.free.min_reader = self.free.version;
        self.free.set_fence();
    }

    pub fn finish(&mut self) {
        self.free.set_fence();
    }

    pub fn page_count(&self) -> u64 {
        self.io.page_count()
    }

    pub fn alloc_page(&mut self, page: Page) -> Result<PageId> {
        if let Some(id) = self.free.pop(&mut self.io)? {
            self.io.stage_page(id, page);
            Ok(id)
        } else {
            Ok(self.io.append_page(page))
        }
    }

    pub fn free_page(&mut self, id: PageId) -> Result<()> {
        let version = self.free.version;
        self.free.push(&mut self.io, id, version)
    }
}

impl PageManager for Pager {
    fn get(&self, id: PageId) -> Result<Arc<Page>> {
        self.io.get(id)
    }

    fn alloc(&mut self, page: Page) -> Result<PageId> {
        self.alloc_page(page)
    }

    fn free(&mut self, id: PageId) -> Result<()> {
        self.free_page(id)
    }
}
