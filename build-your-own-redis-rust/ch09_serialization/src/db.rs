//! KV store backed by the chapter 08 hashtable, with chapter 09 responses.

use crate::hashtable::{HMap, HashLink, HashNode, hash_bytes};
use crate::value::{ERR_UNKNOWN, Value};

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
    pub(crate) nodes: Vec<Entry>,
    pub(crate) free: Vec<usize>,
    pub(crate) map: HMap,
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

    pub fn execute(&mut self, cmd: &[Vec<u8>]) -> Value {
        let Some(name) = cmd.first() else {
            return Value::error(ERR_UNKNOWN, "Empty command");
        };

        if name.eq_ignore_ascii_case(b"get") && cmd.len() == 2 {
            return match self.lookup_id(&cmd[1]) {
                Some(id) => Value::Str(self.nodes[id].val.clone()),
                None => Value::Nil,
            };
        }

        if name.eq_ignore_ascii_case(b"set") && cmd.len() == 3 {
            if let Some(id) = self.lookup_id(&cmd[1]) {
                self.nodes[id].val = cmd[2].clone();
            } else {
                let id = self.alloc(Entry::new(cmd[1].clone(), cmd[2].clone()));
                self.map.insert(&mut self.nodes, id);
            }
            return Value::Nil;
        }

        if name.eq_ignore_ascii_case(b"del") && cmd.len() == 2 {
            let deleted = self.lookup_id(&cmd[1]).is_some_and(|id| {
                if self.map.delete_id(&mut self.nodes, id) {
                    self.nodes[id] = Entry::default();
                    self.free.push(id);
                    true
                } else {
                    false
                }
            });
            return Value::Int(i64::from(deleted));
        }

        if name.eq_ignore_ascii_case(b"keys") && cmd.len() == 1 {
            let mut keys = Vec::with_capacity(self.map.len());
            self.map.foreach(&self.nodes, |_, entry| {
                keys.push(Value::Str(entry.key.clone()));
            });
            return Value::Arr(keys);
        }

        if name.eq_ignore_ascii_case(b"dbsize") && cmd.len() == 1 {
            return Value::Int(self.map.len() as i64);
        }

        if name.eq_ignore_ascii_case(b"ping") && cmd.len() == 1 {
            return Value::Str(b"PONG".to_vec());
        }

        Value::error(ERR_UNKNOWN, "Unknown command")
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

    fn cmd(parts: &[&[u8]]) -> Vec<Vec<u8>> {
        parts.iter().map(|part| part.to_vec()).collect()
    }

    #[test]
    fn get_set_del() {
        let mut db = Db::new();
        assert_eq!(db.execute(&cmd(&[b"set", b"foo", b"bar"])), Value::Nil);
        assert_eq!(
            db.execute(&cmd(&[b"get", b"foo"])),
            Value::Str(b"bar".to_vec())
        );
        assert_eq!(db.execute(&cmd(&[b"del", b"foo"])), Value::Int(1));
        assert_eq!(db.execute(&cmd(&[b"get", b"foo"])), Value::Nil);
        assert_eq!(db.execute(&cmd(&[b"del", b"foo"])), Value::Int(0));
    }

    #[test]
    fn keys_and_dbsize() {
        let mut db = Db::new();
        db.execute(&cmd(&[b"set", b"a", b"1"]));
        db.execute(&cmd(&[b"set", b"b", b"2"]));

        assert_eq!(db.execute(&cmd(&[b"dbsize"])), Value::Int(2));
        let Value::Arr(keys) = db.execute(&cmd(&[b"keys"])) else {
            panic!("expected array");
        };
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&Value::Str(b"a".to_vec())));
        assert!(keys.contains(&Value::Str(b"b".to_vec())));
    }

    #[test]
    fn unknown_command_is_an_error() {
        let mut db = Db::new();
        assert!(matches!(db.execute(&cmd(&[b"nope"])), Value::Err { .. }));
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
                db.execute(&cmd(&[b"get", key.as_bytes()])),
                Value::Str(value.into_bytes())
            );
        }
    }
}
