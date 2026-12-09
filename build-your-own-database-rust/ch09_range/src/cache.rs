//! A small bounded page cache.
//!
//! This is the explicit replacement for the Go book's page-cache-by-mmap. The
//! cache owns `Arc<Page>` handles; evicting an entry never invalidates a page
//! that a tree walk or iterator is still holding.

use std::collections::HashMap;
use std::sync::Arc;

use crate::page::{Page, PageId};

struct Entry {
    page: Arc<Page>,
    last_used: u64,
}

pub struct PageCache {
    capacity: usize,
    entries: HashMap<PageId, Entry>,
    clock: u64,
}

impl PageCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            clock: 0,
        }
    }

    pub fn get(&mut self, id: PageId) -> Option<Arc<Page>> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(&id).map(|entry| {
            entry.last_used = clock;
            entry.page.clone()
        })
    }

    pub fn insert(&mut self, id: PageId, page: Arc<Page>) {
        if self.entries.len() >= self.capacity {
            self.evict_one();
        }
        self.clock += 1;
        self.entries.insert(
            id,
            Entry {
                page,
                last_used: self.clock,
            },
        );
    }

    pub fn remove(&mut self, id: PageId) {
        self.entries.remove(&id);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn evict_one(&mut self) {
        let victim = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(id, _)| *id);
        if let Some(id) = victim {
            self.entries.remove(&id);
        }
    }
}
