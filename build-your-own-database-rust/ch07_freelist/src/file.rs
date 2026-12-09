//! File backends.
//!
//! The database talks to this tiny interface instead of `File` directly. That
//! keeps crash tests deterministic: `MemFile` separates volatile writes from
//! durable bytes, and `sync` is the only operation that moves one to the other.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[cfg(unix)]
use std::os::unix::fs::FileExt;

pub trait FileBackend: Send + Sync {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn write_at(&self, offset: u64, buf: &[u8]) -> io::Result<()>;
    fn sync(&self) -> io::Result<()>;
    fn len(&self) -> io::Result<u64>;

    fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }
}

pub struct RealFile {
    file: File,
}

impl RealFile {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
            // Creating a file updates the containing directory. Syncing the
            // directory makes the name durable, not just the file data.
            let dir = File::open(parent)?;
            dir.sync_all()?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        Ok(Self { file })
    }
}

#[cfg(unix)]
impl FileBackend for RealFile {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.file.read_exact_at(buf, offset)
    }

    fn write_at(&self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.file.write_all_at(buf, offset)
    }

    fn sync(&self) -> io::Result<()> {
        self.file.sync_all()
    }

    fn len(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}

#[cfg(not(unix))]
impl FileBackend for RealFile {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = self.file.try_clone()?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(buf)
    }

    fn write_at(&self, offset: u64, buf: &[u8]) -> io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = self.file.try_clone()?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(buf)
    }

    fn sync(&self) -> io::Result<()> {
        self.file.sync_all()
    }

    fn len(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}

#[derive(Default)]
struct MemState {
    volatile: Vec<u8>,
    durable: Vec<u8>,
    fail_writes: usize,
    fail_syncs: usize,
    fail_write_after_syncs: Option<u64>,
    fail_sync_at: Option<u64>,
    writes: u64,
    syncs: u64,
    sync_attempts: u64,
}

/// A deterministic in-memory file.
///
/// `write_at` only changes the volatile bytes. `sync` copies them to the
/// durable bytes. `crash` throws the volatile bytes away, exactly like losing
/// the OS page cache on power loss.
#[derive(Clone, Default)]
pub struct MemFile {
    state: Arc<Mutex<MemState>>,
}

impl MemFile {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn crash(&self) {
        let mut state = self.state.lock().unwrap();
        state.volatile = state.durable.clone();
    }

    pub fn fail_next_write(&self) {
        self.state.lock().unwrap().fail_writes += 1;
    }

    pub fn fail_next_sync(&self) {
        self.state.lock().unwrap().fail_syncs += 1;
    }

    /// Fail the first write that happens after `n` successful syncs.
    pub fn fail_write_after_syncs(&self, n: u64) {
        self.state.lock().unwrap().fail_write_after_syncs = Some(n);
    }

    /// Fail the `n`-th sync attempt (1-based).
    pub fn fail_sync_at(&self, n: u64) {
        self.state.lock().unwrap().fail_sync_at = Some(n);
    }

    pub fn sync_attempts(&self) -> u64 {
        self.state.lock().unwrap().sync_attempts
    }

    pub fn durable_len(&self) -> u64 {
        self.state.lock().unwrap().durable.len() as u64
    }

    pub fn writes(&self) -> u64 {
        self.state.lock().unwrap().writes
    }

    pub fn syncs(&self) -> u64 {
        self.state.lock().unwrap().syncs
    }
}

impl FileBackend for MemFile {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let state = self.state.lock().unwrap();
        let start = usize::try_from(offset).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "offset does not fit usize")
        })?;
        let end = start
            .checked_add(buf.len())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range overflow"))?;
        if end > state.volatile.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "read past end of memory file",
            ));
        }
        buf.copy_from_slice(&state.volatile[start..end]);
        Ok(())
    }

    fn write_at(&self, offset: u64, buf: &[u8]) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.fail_writes > 0 {
            state.fail_writes -= 1;
            return Err(io::Error::other("injected write failure"));
        }
        if let Some(after) = state.fail_write_after_syncs
            && state.syncs >= after
        {
            state.fail_write_after_syncs = None;
            return Err(io::Error::other("injected write failure after sync"));
        }
        let start = usize::try_from(offset).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "offset does not fit usize")
        })?;
        let end = start
            .checked_add(buf.len())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range overflow"))?;
        if state.volatile.len() < end {
            state.volatile.resize(end, 0);
        }
        state.volatile[start..end].copy_from_slice(buf);
        state.writes += 1;
        Ok(())
    }

    fn sync(&self) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.sync_attempts += 1;
        if let Some(fail_at) = state.fail_sync_at
            && state.sync_attempts == fail_at
        {
            state.fail_sync_at = None;
            return Err(io::Error::other("injected sync failure"));
        }
        if state.fail_syncs > 0 {
            state.fail_syncs -= 1;
            return Err(io::Error::other("injected sync failure"));
        }
        state.durable = state.volatile.clone();
        state.syncs += 1;
        Ok(())
    }

    fn len(&self) -> io::Result<u64> {
        Ok(self.state.lock().unwrap().volatile.len() as u64)
    }
}
