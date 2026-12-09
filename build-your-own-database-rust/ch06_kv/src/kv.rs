//! The append-only key-value store.
//!
//! A set or delete builds new pages with the copy-on-write B+tree, appends
//! them, fsyncs the data, then atomically switches the root pointer in the
//! meta page and fsyncs again.

use std::path::Path;
use std::sync::Arc;

use crate::btree::{BTree, check_limits};
use crate::error::{Error, Result};
use crate::file::{FileBackend, RealFile};
use crate::page::{PAGE_SIZE, PageId};
use crate::pager::PageIo;

pub const DB_SIG: &[u8; 16] = b"BuildYourOwnDB06";
pub const META_SIZE: usize = 32;

pub struct Kv {
    tree: BTree,
    io: PageIo,
    failed: bool,
    phase2_failed: bool,
}

impl Kv {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file = RealFile::open(path)?;
        Self::open_backend(Arc::new(file))
    }

    pub fn open_backend(file: Arc<dyn FileBackend>) -> Result<Self> {
        let len = file.len()?;
        if len == 0 {
            return Ok(Self {
                tree: BTree::new(),
                io: PageIo::new(file, 1),
                failed: false,
                phase2_failed: false,
            });
        }
        if len < META_SIZE as u64 {
            return Err(Error::Corrupted("file is shorter than a meta page"));
        }
        let probe = PageIo::new(file.clone(), 0);
        let mut meta = [0u8; META_SIZE];
        probe.read_meta(&mut meta)?;
        let (root, page_used) = load_meta(&meta)?;
        if page_used == 0 {
            return Err(Error::Corrupted("meta page says zero pages are used"));
        }
        if len < page_used * PAGE_SIZE as u64 {
            return Err(Error::Corrupted("file is shorter than the meta page count"));
        }
        Ok(Self {
            tree: BTree { root },
            io: PageIo::new(file, page_used),
            failed: false,
            phase2_failed: false,
        })
    }

    pub fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.tree.get(&self.io, key)
    }

    pub fn set(&mut self, key: &[u8], val: &[u8]) -> Result<()> {
        check_limits(key, val)?;
        let old_root = self.tree.root;
        self.phase2_failed = false;
        if let Err(err) = self.tree.insert(&mut self.io, key, val) {
            self.tree.root = old_root;
            self.io.rollback();
            return Err(err);
        }
        let result = self.commit();
        if result.is_err() && !self.phase2_failed {
            self.tree.root = old_root;
            self.io.rollback();
        }
        result
    }

    pub fn delete(&mut self, key: &[u8]) -> Result<bool> {
        if key.is_empty() {
            return Err(Error::EmptyKey);
        }
        let old_root = self.tree.root;
        self.phase2_failed = false;
        let deleted = match self.tree.delete(&mut self.io, key) {
            Ok(deleted) => deleted,
            Err(err) => {
                self.tree.root = old_root;
                self.io.rollback();
                return Err(err);
            }
        };
        if !deleted {
            return Ok(false);
        }
        let result = self.commit();
        if result.is_err() && !self.phase2_failed {
            self.tree.root = old_root;
            self.io.rollback();
        }
        result.map(|_| true)
    }

    pub fn root(&self) -> PageId {
        self.tree.root
    }

    pub fn page_count(&self) -> u64 {
        self.io.page_count()
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }

    fn commit(&mut self) -> Result<()> {
        self.phase2_failed = false;

        // A previous phase-2 failure left the on-disk meta page unknown.
        // Rewrite the known in-memory state before appending more pages.
        if self.failed {
            let meta = save_meta(self.tree.root, self.io.page_count());
            self.io.write_meta(&meta)?;
            self.io.sync()?;
            self.failed = false;
        }

        // Phase 1: all new pages must reach disk before the root pointer.
        self.io.write_pending()?;

        // Phase 2: switch the root atomically and make it durable.
        let meta = save_meta(self.tree.root, self.io.page_count());
        match self.io.write_meta(&meta).and_then(|_| self.io.sync()) {
            Ok(()) => {
                self.io.finish_pending();
                Ok(())
            }
            Err(err) => {
                self.io.finish_pending();
                self.failed = true;
                self.phase2_failed = true;
                Err(err)
            }
        }
    }
}

pub fn save_meta(root: PageId, page_used: u64) -> [u8; META_SIZE] {
    let mut data = [0u8; META_SIZE];
    data[..16].copy_from_slice(DB_SIG);
    data[16..24].copy_from_slice(&root.0.to_le_bytes());
    data[24..32].copy_from_slice(&page_used.to_le_bytes());
    data
}

pub fn load_meta(data: &[u8]) -> Result<(PageId, u64)> {
    if data.len() < META_SIZE {
        return Err(Error::Corrupted("meta page is truncated"));
    }
    if &data[..16] != DB_SIG {
        return Err(Error::Corrupted("bad database signature"));
    }
    let root = u64::from_le_bytes(data[16..24].try_into().expect("8 bytes"));
    let page_used = u64::from_le_bytes(data[24..32].try_into().expect("8 bytes"));
    Ok((PageId(root), page_used))
}
