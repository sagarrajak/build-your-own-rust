//! Chapter 4: B+tree nodes and insertion.
//!
//! The book starts from a byte-array node and a copy-on-write tree. This crate
//! keeps the same on-disk format and algorithms, but expresses node reads as
//! zero-copy `NodeRef` views and node writes as `NodeBuilder` values.

#![forbid(unsafe_code)]

pub mod btree;
pub mod error;
pub mod mem;
pub mod node;
pub mod page;

pub use btree::{BTree, MAX_KEY_SIZE, MAX_VAL_SIZE, PageManager, TreeStats};
pub use error::{Error, Result};
pub use mem::MemPager;
pub use node::{NodeBuilder, NodeRef, NodeType};
pub use page::{PAGE_SIZE, Page, PageId};
