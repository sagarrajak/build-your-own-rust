//! Chapter 6: an append-only durable KV store.
//!
//! The B+tree from chapters 4-5 is unchanged. This chapter supplies the three
//! page operations it needs: read a page, append a page, and free a page
//! (a no-op here), plus the two-phase commit that makes updates atomic.

#![forbid(unsafe_code)]

pub mod btree;
pub mod cache;
pub mod error;
pub mod file;
pub mod kv;
pub mod mem;
pub mod node;
pub mod page;
pub mod pager;

pub use btree::{BTree, MAX_KEY_SIZE, MAX_VAL_SIZE, PageManager, TreeStats};
pub use error::{Error, Result};
pub use file::{FileBackend, MemFile, RealFile};
pub use kv::{DB_SIG, Kv, META_SIZE, load_meta, save_meta};
pub use mem::MemPager;
pub use node::{NodeBuilder, NodeRef, NodeType};
pub use page::{PAGE_SIZE, Page, PageId};
pub use pager::PageIo;
