//! Placeholder KV store, backed by `std::collections::HashMap`.
//!
//! Chapter 08 replaces this with the book's own chaining hashtable.

use std::collections::HashMap;

use crate::request::Response;

#[derive(Default)]
pub struct Db {
    data: HashMap<Vec<u8>, Vec<u8>>,
}

impl Db {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn execute(&mut self, cmd: &[Vec<u8>]) -> Response {
        let Some(name) = cmd.first() else {
            return Response::error();
        };

        if name.eq_ignore_ascii_case(b"get") && cmd.len() == 2 {
            return match self.data.get(&cmd[1]) {
                Some(value) => Response::ok_with(value.clone()),
                None => Response::not_found(),
            };
        }

        if name.eq_ignore_ascii_case(b"set") && cmd.len() == 3 {
            self.data.insert(cmd[1].clone(), cmd[2].clone());
            return Response::ok();
        }

        if name.eq_ignore_ascii_case(b"del") && cmd.len() == 2 {
            self.data.remove(&cmd[1]);
            return Response::ok();
        }

        Response::error()
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(value: &[u8]) -> Vec<u8> {
        value.to_vec()
    }

    #[test]
    fn get_set_del() {
        let mut db = Db::new();

        let reply = db.execute(&[bytes(b"set"), bytes(b"foo"), bytes(b"bar")]);
        assert_eq!(reply.status, crate::request::RES_OK);

        let reply = db.execute(&[bytes(b"get"), bytes(b"foo")]);
        assert_eq!(reply, Response::ok_with(b"bar"));

        let reply = db.execute(&[bytes(b"del"), bytes(b"foo")]);
        assert_eq!(reply.status, crate::request::RES_OK);

        let reply = db.execute(&[bytes(b"get"), bytes(b"foo")]);
        assert_eq!(reply.status, crate::request::RES_NX);
    }

    #[test]
    fn unknown_command_is_an_error() {
        let mut db = Db::new();
        let reply = db.execute(&[bytes(b"nope")]);
        assert_eq!(reply.status, crate::request::RES_ERR);
    }

    #[test]
    fn overwrites_existing_value() {
        let mut db = Db::new();
        db.execute(&[bytes(b"set"), bytes(b"k"), bytes(b"one")]);
        db.execute(&[bytes(b"set"), bytes(b"k"), bytes(b"two")]);
        let reply = db.execute(&[bytes(b"get"), bytes(b"k")]);
        assert_eq!(reply.data, b"two");
        assert_eq!(db.len(), 1);
    }
}
