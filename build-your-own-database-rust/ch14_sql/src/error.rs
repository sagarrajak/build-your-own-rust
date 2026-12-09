//! Typed errors shared by every layer of the database.

use std::fmt;

use crate::page::PageId;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Corrupted(&'static str),
    BadPage(PageId),
    KeyTooLarge {
        size: usize,
        max: usize,
    },
    ValueTooLarge {
        size: usize,
        max: usize,
    },
    PageFull {
        needed: usize,
        page: usize,
    },
    EmptyKey,
    NotFound(&'static str),
    InvalidTableDef(String),
    TableNotFound(String),
    DuplicateTable(String),
    MissingColumn(String),
    UnexpectedColumn(String),
    TypeMismatch {
        column: String,
        expected: &'static str,
    },
    LockPoisoned,
    Parse(String),
    Query(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "io error: {err}"),
            Error::Corrupted(what) => write!(f, "corrupted database: {what}"),
            Error::BadPage(id) => write!(f, "bad page pointer: {}", id.0),
            Error::KeyTooLarge { size, max } => {
                write!(f, "key is {size} bytes, the limit is {max}")
            }
            Error::ValueTooLarge { size, max } => {
                write!(f, "value is {size} bytes, the limit is {max}")
            }
            Error::PageFull { needed, page } => {
                write!(f, "node needs {needed} bytes, page size is {page}")
            }
            Error::EmptyKey => write!(f, "keys must not be empty"),
            Error::NotFound(what) => write!(f, "not found: {what}"),
            Error::InvalidTableDef(msg) => write!(f, "invalid table definition: {msg}"),
            Error::TableNotFound(name) => write!(f, "table not found: {name}"),
            Error::DuplicateTable(name) => write!(f, "table already exists: {name}"),
            Error::MissingColumn(name) => write!(f, "missing column: {name}"),
            Error::UnexpectedColumn(name) => write!(f, "unexpected column: {name}"),
            Error::TypeMismatch { column, expected } => {
                write!(f, "column {column} expects {expected}")
            }
            Error::LockPoisoned => write!(f, "database lock was poisoned"),
            Error::Parse(message) => write!(f, "parse error: {message}"),
            Error::Query(message) => write!(f, "query error: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
