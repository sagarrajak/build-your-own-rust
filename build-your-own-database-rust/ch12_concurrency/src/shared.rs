//! A thread-safe handle for concurrent readers and a serialized writer.
//!
//! Rust's `RwLock` gives the same high-level guarantee the book implements
//! with copy-on-write snapshots: readers never observe a half-applied
//! transaction, and a writer is exclusive. Multiple readers run at the same
//! time. The lower-level copy-on-write tree and versioned free list remain the
//! memory-management machinery; this type provides the process-level gate.

use std::path::Path;
use std::sync::{Arc, RwLock};

use crate::error::Result;
use crate::file::FileBackend;
use crate::table::Database;

pub struct SharedDb {
    inner: RwLock<Database>,
}

impl SharedDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            inner: RwLock::new(Database::open(path)?),
        })
    }

    pub fn open_backend(file: Arc<dyn FileBackend>) -> Result<Self> {
        Ok(Self {
            inner: RwLock::new(Database::open_backend(file)?),
        })
    }

    /// Run a read-only closure. Many readers may hold this lock at once.
    pub fn read<T>(&self, f: impl FnOnce(&Database) -> Result<T>) -> Result<T> {
        let db = self
            .inner
            .read()
            .map_err(|_| crate::error::Error::LockPoisoned)?;
        f(&db)
    }

    /// Run a writer closure. Only one writer exists, and it is exclusive with
    /// every reader for the duration of the closure.
    pub fn write<T>(&self, f: impl FnOnce(&mut Database) -> Result<T>) -> Result<T> {
        let mut db = self
            .inner
            .write()
            .map_err(|_| crate::error::Error::LockPoisoned)?;
        f(&mut db)
    }
}
