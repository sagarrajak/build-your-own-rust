//! Chapter 7: a reusable set of disk pages.
//!
//! The append-only store from chapter 6 now allocates through a durable free
//! list and writes reused pages in place. The meta page carries the tree root
//! and both ends of the list, so the root switch and the freelist update are
//! committed together.

#![forbid(unsafe_code)]

pub mod btree;
pub mod cache;
pub mod error;
pub mod exec;
pub mod file;
pub mod freelist;
pub mod kv;
pub mod mem;
pub mod node;
pub mod page;
pub mod pager;
pub mod query;
pub mod record;
pub mod shared;
pub mod table;

pub use btree::{BTree, Cmp, Cursor, MAX_KEY_SIZE, MAX_VAL_SIZE, PageManager, TreeStats, cmp_ok};
pub use error::{Error, Result};
pub use exec::{QueryResult, eval, execute};
pub use file::{FileBackend, MemFile, RealFile};
pub use freelist::{FREE_LIST_CAP, FreeList};
pub use kv::{DB_SIG, Kv, META_SIZE, Meta, load_meta, save_meta};
pub use kv::{Snapshot as KvSnapshot, UpdateMode, UpdateResult};
pub use mem::MemPager;
pub use node::{NodeBuilder, NodeRef, NodeType};
pub use page::{PAGE_SIZE, Page, PageId};
pub use pager::{PageIo, Pager};
pub use query::{
    BinaryOp, Delete, Expr, Insert, InsertMode, ScanOptions, Select, Statement, UnaryOp, Update,
    parse, parse_bytes,
};
pub use record::{ColumnType, Record, Value, decode_values, encode_values};
pub use shared::SharedDb;
pub use table::{Database, DbTx, TableDef, decode_table_def, def_cols, encode_table_def};
