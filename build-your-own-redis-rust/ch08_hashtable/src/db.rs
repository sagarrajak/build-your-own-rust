//! KV store backed by the chapter 08 hashtable.

use crate::hashtable::{HMap, HashLink, HashNode, hash_bytes};
use crate::request::Response;

#[derive(Default)]
pub struct Entry {
    pub key: Vec<u8>,
    pub val: Vec<u8>,
    pub hash: HashLink,
}

impl Entry {
    fn new(key: Vec<u8>, val: Vec<u8>) -> Self {
        let hash = HashLink::new(hash_bytes(&key));
        Self { key, val, hash }
    }
}

impl HashNode for Entry {
    fn hash_link(&self) -> &HashLink {
        &self.hash
    }

    fn hash_link_mut(&mut self) -> &mut HashLink {
        &mut self.hash
    }
}

#[derive(Default)]
pub struct Db {
    nodes: Vec<Entry>,
    free: Vec<usize>,
    map: HMap,
}

impl Db {
    pub fn new() -> Self {
        Self::default()
    }

    fn alloc(&mut self, entry: Entry) -> usize {
        if let Some(id) = self.free.pop() {
            self.nodes[id] = entry;
            id
        } else {
            self.nodes.push(entry);
            self.nodes.len() - 1
        }
    }

    fn lookup_id(&mut self, key: &[u8]) -> Option<usize> {
        let hcode = hash_bytes(key);
        self.map
            .lookup(&mut self.nodes, hcode, |entry| entry.key == key)
    }

    pub fn execute(&mut self, cmd: &[Vec<u8>]) -> Response {
        let Some(name) = cmd.first() else {
            return Response::error();
        };

        if name.eq_ignore_ascii_case(b"get") && cmd.len() == 2 {
            return match self.lookup_id(&cmd[1]) {
                Some(id) => Response::ok_with(self.nodes[id].val.clone()),
                None => Response::not_found(),
            };
        }

        if name.eq_ignore_ascii_case(b"set") && cmd.len() == 3 {
            if let Some(id) = self.lookup_id(&cmd[1]) {
                self.nodes[id].val = cmd[2].clone();
            } else {
                let id = self.alloc(Entry::new(cmd[1].clone(), cmd[2].clone()));
                self.map.insert(&mut self.nodes, id);
            }
            return Response::ok();
        }

        if name.eq_ignore_ascii_case(b"del") && cmd.len() == 2 {
            if let Some(id) = self.lookup_id(&cmd[1])
                && self.map.delete_id(&mut self.nodes, id)
            {
                self.nodes[id] = Entry::default();
                self.free.push(id);
            }
            return Response::ok();
        }

        Response::error()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::{RES_ERR, RES_NX, RES_OK};

    fn cmd(parts: &[&[u8]]) -> Vec<Vec<u8>> {
        parts.iter().map(|part| part.to_vec()).collect()
    }

    #[test]
    fn get_set_del() {
        let mut db = Db::new();
        assert_eq!(db.execute(&cmd(&[b"set", b"foo", b"bar"])).status, RES_OK);
        assert_eq!(db.execute(&cmd(&[b"get", b"foo"])).data, b"bar".to_vec());
        assert_eq!(db.execute(&cmd(&[b"del", b"foo"])).status, RES_OK);
        assert_eq!(db.execute(&cmd(&[b"get", b"foo"])).status, RES_NX);
        assert_eq!(db.len(), 0);
    }

    #[test]
    fn overwrite_does_not_leak_nodes() {
        let mut db = Db::new();
        for i in 0..100 {
            let value = format!("v{i}");
            db.execute(&cmd(&[b"set", b"k", value.as_bytes()]));
        }
        assert_eq!(db.len(), 1);
        assert_eq!(db.execute(&cmd(&[b"get", b"k"])).data, b"v99");
    }

    #[test]
    fn reuses_freed_slots() {
        let mut db = Db::new();
        db.execute(&cmd(&[b"set", b"a", b"1"]));
        db.execute(&cmd(&[b"del", b"a"]));
        db.execute(&cmd(&[b"set", b"b", b"2"]));
        assert_eq!(db.len(), 1);
        assert_eq!(db.nodes.len(), 1);
        assert_eq!(db.execute(&cmd(&[b"get", b"b"])).data, b"2");
    }

    #[test]
    fn unknown_command_is_an_error() {
        let mut db = Db::new();
        assert_eq!(db.execute(&cmd(&[b"nope"])).status, RES_ERR);
    }

    #[test]
    fn many_keys_trigger_rehashing() {
        let mut db = Db::new();
        for i in 0..2000 {
            let key = format!("key-{i}");
            let value = format!("value-{i}");
            db.execute(&cmd(&[b"set", key.as_bytes(), value.as_bytes()]));
        }
        assert_eq!(db.len(), 2000);
        for i in 0..2000 {
            let key = format!("key-{i}");
            let value = format!("value-{i}");
            assert_eq!(
                db.execute(&cmd(&[b"get", key.as_bytes()])).data,
                value.as_bytes()
            );
        }
    }
}
