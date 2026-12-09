//! The KV store with a durable free list.

use std::path::Path;
use std::sync::Arc;

use crate::btree::{BTree, Cmp, Cursor, check_limits};
use crate::error::{Error, Result};
use crate::file::{FileBackend, RealFile};
use crate::freelist::FreeList;
use crate::page::{PAGE_SIZE, PageId};
use crate::pager::{PageIo, Pager};

pub const DB_SIG: &[u8; 16] = b"BuildYourOwnDB07";
pub const META_SIZE: usize = 72;

pub struct Kv {
    tree: BTree,
    pager: Pager,
    failed: bool,
    phase2_failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateMode {
    Upsert,
    InsertOnly,
    UpdateOnly,
}

#[derive(Debug, Default)]
pub struct UpdateResult {
    pub inserted: bool,
    pub updated: bool,
    pub old: Option<Vec<u8>>,
}

impl Kv {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file = RealFile::open(path)?;
        Self::open_backend(Arc::new(file))
    }

    pub fn open_backend(file: Arc<dyn FileBackend>) -> Result<Self> {
        let len = file.len()?;
        if len == 0 {
            let mut pager = Pager::open_empty(file)?;
            // Reserve page 0 (meta) and page 1 (the first free-list node).
            // Committing this tiny state immediately means a later rollback
            // can never discard the free list itself.
            let meta = save_meta(PageId::ZERO, pager.page_count(), &pager.free);
            pager.io.write_pending()?;
            pager.io.write_meta(&meta)?;
            pager.io.sync()?;
            pager.io.finish_pending();
            return Ok(Self {
                tree: BTree::new(),
                pager,
                failed: false,
                phase2_failed: false,
            });
        }
        if len < META_SIZE as u64 {
            return Err(Error::Corrupted("file is shorter than a meta page"));
        }
        let mut meta = [0u8; META_SIZE];
        file.read_at(0, &mut meta)?;
        let meta = load_meta(&meta)?;
        if meta.page_used == 0 {
            return Err(Error::Corrupted("meta page says zero pages are used"));
        }
        if len < meta.page_used * PAGE_SIZE as u64 {
            return Err(Error::Corrupted("file is shorter than the meta page count"));
        }
        let probe = PageIo::new(file.clone(), meta.page_used);
        let free = FreeList::load(
            &probe,
            meta.free_head,
            meta.free_head_seq,
            meta.free_tail,
            meta.free_tail_seq,
            meta.version,
        )?;
        Ok(Self {
            tree: BTree { root: meta.root },
            pager: Pager::load(file, meta.page_used, free),
            failed: false,
            phase2_failed: false,
        })
    }

    pub fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.tree.get(&self.pager, key)
    }

    pub fn seek(&self, key: &[u8], cmp: Cmp) -> Result<Option<Cursor>> {
        self.tree.seek(&self.pager, key, cmp)
    }

    pub fn cursor_next(&self, cursor: &mut Cursor) -> Result<()> {
        cursor.next(&self.pager)
    }

    pub fn cursor_prev(&self, cursor: &mut Cursor) -> Result<()> {
        cursor.prev(&self.pager)
    }

    pub fn begin(&mut self) -> Snapshot {
        self.pager.begin();
        Snapshot {
            root: self.tree.root,
            free: self.pager.free.clone(),
            failed: self.failed,
        }
    }

    pub fn abort(&mut self, snapshot: Snapshot) {
        self.tree.root = snapshot.root;
        self.pager.free = snapshot.free;
        self.failed = snapshot.failed;
        self.phase2_failed = false;
        self.pager.io.rollback();
    }

    pub fn commit(&mut self) -> Result<()> {
        self.commit_internal()
    }

    pub fn phase2_failed(&self) -> bool {
        self.phase2_failed
    }

    pub fn stage_set(&mut self, key: &[u8], val: &[u8]) -> Result<()> {
        check_limits(key, val)?;
        let old_root = self.tree.root;
        let old_free = self.pager.free.clone();
        if let Err(err) = self.tree.insert(&mut self.pager, key, val) {
            self.tree.root = old_root;
            self.pager.free = old_free;
            return Err(err);
        }
        Ok(())
    }

    pub fn stage_update(
        &mut self,
        key: &[u8],
        val: &[u8],
        mode: UpdateMode,
    ) -> Result<UpdateResult> {
        let old = self.get(key)?;
        match mode {
            UpdateMode::InsertOnly if old.is_some() => {
                return Ok(UpdateResult {
                    inserted: false,
                    updated: false,
                    old,
                });
            }
            UpdateMode::UpdateOnly if old.is_none() => {
                return Ok(UpdateResult {
                    inserted: false,
                    updated: false,
                    old: None,
                });
            }
            _ => {}
        }
        let inserted = old.is_none();
        self.stage_set(key, val)?;
        Ok(UpdateResult {
            inserted,
            updated: true,
            old,
        })
    }

    pub fn stage_delete(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        if key.is_empty() {
            return Err(Error::EmptyKey);
        }
        let old = self.get(key)?;
        if old.is_none() {
            return Ok(None);
        }
        let old_root = self.tree.root;
        let old_free = self.pager.free.clone();
        match self.tree.delete(&mut self.pager, key) {
            Ok(true) => Ok(old),
            Ok(false) => {
                self.tree.root = old_root;
                self.pager.free = old_free;
                Ok(None)
            }
            Err(err) => {
                self.tree.root = old_root;
                self.pager.free = old_free;
                Err(err)
            }
        }
    }

    pub fn set(&mut self, key: &[u8], val: &[u8]) -> Result<()> {
        let snapshot = self.begin();
        if let Err(err) = self.stage_set(key, val) {
            self.abort(snapshot);
            return Err(err);
        }
        self.finish_auto(snapshot)
    }

    pub fn update(&mut self, key: &[u8], val: &[u8], mode: UpdateMode) -> Result<UpdateResult> {
        let snapshot = self.begin();
        let result = match self.stage_update(key, val, mode) {
            Ok(result) => result,
            Err(err) => {
                self.abort(snapshot);
                return Err(err);
            }
        };
        self.finish_auto(snapshot)?;
        Ok(result)
    }

    pub fn delete_value(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let snapshot = self.begin();
        let old = match self.stage_delete(key) {
            Ok(old) => old,
            Err(err) => {
                self.abort(snapshot);
                return Err(err);
            }
        };
        if old.is_none() {
            self.abort(snapshot);
            return Ok(None);
        }
        self.finish_auto(snapshot)?;
        Ok(old)
    }

    pub fn delete(&mut self, key: &[u8]) -> Result<bool> {
        Ok(self.delete_value(key)?.is_some())
    }

    fn finish_auto(&mut self, snapshot: Snapshot) -> Result<()> {
        match self.commit() {
            Ok(()) => Ok(()),
            Err(err) => {
                if !self.phase2_failed {
                    self.abort(snapshot);
                }
                Err(err)
            }
        }
    }

    pub fn root(&self) -> PageId {
        self.tree.root
    }

    pub fn page_count(&self) -> u64 {
        self.pager.page_count()
    }

    pub fn free_nodes(&self) -> usize {
        self.pager.free.node_count()
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }

    fn commit_internal(&mut self) -> Result<()> {
        self.phase2_failed = false;

        if self.failed {
            let meta = save_meta(self.tree.root, self.pager.page_count(), &self.pager.free);
            self.pager.io.write_meta(&meta)?;
            self.pager.io.sync()?;
            self.failed = false;
        }

        self.pager.io.write_pending()?;
        let meta = save_meta(self.tree.root, self.pager.page_count(), &self.pager.free);
        match self
            .pager
            .io
            .write_meta(&meta)
            .and_then(|_| self.pager.io.sync())
        {
            Ok(()) => {
                self.pager.io.finish_pending();
                self.pager.finish();
                Ok(())
            }
            Err(err) => {
                self.pager.io.finish_pending();
                self.failed = true;
                self.phase2_failed = true;
                Err(err)
            }
        }
    }
}

#[derive(Clone)]
pub struct Snapshot {
    root: PageId,
    free: FreeList,
    failed: bool,
}

pub struct Meta {
    pub root: PageId,
    pub page_used: u64,
    pub free_head: PageId,
    pub free_head_seq: u64,
    pub free_tail: PageId,
    pub free_tail_seq: u64,
    pub version: u64,
}

pub fn save_meta(root: PageId, page_used: u64, free: &FreeList) -> [u8; META_SIZE] {
    let mut data = [0u8; META_SIZE];
    data[..16].copy_from_slice(DB_SIG);
    data[16..24].copy_from_slice(&root.0.to_le_bytes());
    data[24..32].copy_from_slice(&page_used.to_le_bytes());
    data[32..40].copy_from_slice(&free.head.0.to_le_bytes());
    data[40..48].copy_from_slice(&free.head_seq.to_le_bytes());
    data[48..56].copy_from_slice(&free.tail.0.to_le_bytes());
    data[56..64].copy_from_slice(&free.tail_seq.to_le_bytes());
    data[64..72].copy_from_slice(&free.version.to_le_bytes());
    data
}

pub fn load_meta(data: &[u8]) -> Result<Meta> {
    if data.len() < META_SIZE {
        return Err(Error::Corrupted("meta page is truncated"));
    }
    if &data[..16] != DB_SIG {
        return Err(Error::Corrupted("bad database signature"));
    }
    Ok(Meta {
        root: PageId(read_u64(data, 16)),
        page_used: read_u64(data, 24),
        free_head: PageId(read_u64(data, 32)),
        free_head_seq: read_u64(data, 40),
        free_tail: PageId(read_u64(data, 48)),
        free_tail_seq: read_u64(data, 56),
        version: read_u64(data, 64),
    })
}

fn read_u64(data: &[u8], pos: usize) -> u64 {
    u64::from_le_bytes(data[pos..pos + 8].try_into().expect("8 bytes"))
}
