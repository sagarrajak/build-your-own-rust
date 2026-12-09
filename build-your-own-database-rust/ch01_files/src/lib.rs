//! Chapter 1: from files to databases.
//!
//! Three small pieces:
//!
//! * `save_data_v1` overwrites a file in place and shows why it is not atomic.
//! * `save_data_v2` writes a temporary file, fsyncs it, renames it, and fsyncs
//!   the containing directory.
//! * `AppendLog` stores length-prefixed, checksummed records and ignores a
//!   torn final record when reading.

#![forbid(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Overwrite a file in place. This can leave an empty or half-written file.
pub fn save_data_v1(path: impl AsRef<Path>, data: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

/// Write to a temporary file, fsync, rename, then fsync the directory.
pub fn save_data_v2(path: impl AsRef<Path>, data: &[u8]) -> std::io::Result<()> {
    let path = path.as_ref();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let tmp = temp_path(path);
    let result = write_temp_and_rename(&tmp, path, data);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_temp_and_rename(tmp: &Path, path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    std::fs::rename(tmp, path)?;
    sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))
}

fn temp_path(path: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "byodb".into());
    path.with_file_name(format!(".{name}.tmp.{}.{counter}", std::process::id()))
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    let dir = File::open(dir)?;
    dir.sync_all()
}

/// An append-only log with a checksum on every record.
pub struct AppendLog {
    file: File,
}

impl AppendLog {
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)?;
        Ok(Self { file })
    }

    pub fn append(&mut self, payload: &[u8]) -> std::io::Result<()> {
        let mut header = [0u8; 8];
        header[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        header[4..].copy_from_slice(&checksum(payload).to_le_bytes());
        self.file.write_all(&header)?;
        self.file.write_all(payload)?;
        Ok(())
    }

    pub fn sync(&self) -> std::io::Result<()> {
        self.file.sync_all()
    }
}

pub fn read_log(path: impl AsRef<Path>) -> std::io::Result<Vec<Vec<u8>>> {
    let mut data = Vec::new();
    File::open(path)?.read_to_end(&mut data)?;
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let len = u32::from_le_bytes(data[pos..pos + 4].try_into().expect("4 bytes")) as usize;
        let want = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().expect("4 bytes"));
        let start = pos + 8;
        let Some(end) = start.checked_add(len) else {
            break;
        };
        if end > data.len() {
            break;
        }
        let payload = &data[start..end];
        if checksum(payload) != want {
            break;
        }
        out.push(payload.to_vec());
        pos = end;
    }
    Ok(out)
}

fn checksum(data: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for byte in data {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}
