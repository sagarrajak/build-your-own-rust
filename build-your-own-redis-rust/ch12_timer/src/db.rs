//! KV store with string and sorted-set values.
//!
//! The top-level `Entry` may hold either a string or a `ZSet`. A `ZSet` is
//! itself dual-indexed: by name (hashtable) and by (score, name) (AVL tree).

use crate::hashtable::{HMap, HashLink, HashNode, hash_bytes};
use crate::value::{ERR_BAD_ARG, ERR_UNKNOWN, ERR_WRONGTYPE, Value};
use crate::zset::ZSet;

pub enum EntryValue {
    Str(Vec<u8>),
    ZSet(ZSet),
}

impl Default for EntryValue {
    fn default() -> Self {
        Self::Str(Vec::new())
    }
}

#[derive(Default)]
pub struct Entry {
    pub key: Vec<u8>,
    pub value: EntryValue,
    pub hash: HashLink,
}

impl Entry {
    fn new_str(key: Vec<u8>, value: Vec<u8>) -> Self {
        Self {
            hash: HashLink::new(hash_bytes(&key)),
            key,
            value: EntryValue::Str(value),
        }
    }

    fn new_zset(key: Vec<u8>) -> Self {
        Self {
            hash: HashLink::new(hash_bytes(&key)),
            key,
            value: EntryValue::ZSet(ZSet::new()),
        }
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

    fn remove_entry(&mut self, id: usize) -> Option<Entry> {
        if !self.map.delete_id(&mut self.nodes, id) {
            return None;
        }
        let entry = std::mem::take(&mut self.nodes[id]);
        self.free.push(id);
        Some(entry)
    }

    pub fn execute(&mut self, cmd: &[Vec<u8>]) -> Value {
        let Some(name) = cmd.first() else {
            return Value::error(ERR_UNKNOWN, "Empty command");
        };

        if name.eq_ignore_ascii_case(b"get") && cmd.len() == 2 {
            return match self.lookup_id(&cmd[1]) {
                None => Value::Nil,
                Some(id) => match &self.nodes[id].value {
                    EntryValue::Str(value) => Value::Str(value.clone()),
                    EntryValue::ZSet(_) => wrong_type(),
                },
            };
        }

        if name.eq_ignore_ascii_case(b"set") && cmd.len() == 3 {
            if let Some(id) = self.lookup_id(&cmd[1]) {
                self.nodes[id].value = EntryValue::Str(cmd[2].clone());
            } else {
                let id = self.alloc(Entry::new_str(cmd[1].clone(), cmd[2].clone()));
                self.map.insert(&mut self.nodes, id);
            }
            return Value::Nil;
        }

        if name.eq_ignore_ascii_case(b"del") && cmd.len() == 2 {
            let deleted = self
                .lookup_id(&cmd[1])
                .and_then(|id| self.remove_entry(id))
                .is_some();
            return Value::Int(if deleted { 1 } else { 0 });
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

        if name.eq_ignore_ascii_case(b"zadd") && cmd.len() == 4 {
            let Some(score) = parse_score(&cmd[2]) else {
                return Value::error(ERR_BAD_ARG, "score is not a valid number");
            };

            let id = match self.lookup_id(&cmd[1]) {
                Some(id) => id,
                None => {
                    let id = self.alloc(Entry::new_zset(cmd[1].clone()));
                    self.map.insert(&mut self.nodes, id);
                    id
                }
            };

            return match &mut self.nodes[id].value {
                EntryValue::ZSet(zset) => {
                    let added = zset.insert(&cmd[3], score);
                    Value::Int(if added { 1 } else { 0 })
                }
                EntryValue::Str(_) => wrong_type(),
            };
        }

        if name.eq_ignore_ascii_case(b"zscore") && cmd.len() == 3 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Nil;
            };
            return match &mut self.nodes[id].value {
                EntryValue::ZSet(zset) => match zset.lookup(&cmd[2]) {
                    Some(member) => Value::Dbl(zset.score(member)),
                    None => Value::Nil,
                },
                EntryValue::Str(_) => wrong_type(),
            };
        }

        if name.eq_ignore_ascii_case(b"zrem") && cmd.len() == 3 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Int(0);
            };

            let mut remove_key = false;
            let reply = match &mut self.nodes[id].value {
                EntryValue::ZSet(zset) => match zset.lookup(&cmd[2]) {
                    Some(member) => {
                        zset.delete(member);
                        remove_key = zset.is_empty();
                        Value::Int(1)
                    }
                    None => Value::Int(0),
                },
                EntryValue::Str(_) => wrong_type(),
            };

            if remove_key {
                self.remove_entry(id);
            }
            return reply;
        }

        if name.eq_ignore_ascii_case(b"zcard") && cmd.len() == 2 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Int(0);
            };
            return match &self.nodes[id].value {
                EntryValue::ZSet(zset) => Value::Int(zset.len() as i64),
                EntryValue::Str(_) => wrong_type(),
            };
        }

        if name.eq_ignore_ascii_case(b"zrank") && cmd.len() == 3 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Nil;
            };
            return match &mut self.nodes[id].value {
                EntryValue::ZSet(zset) => match zset.lookup(&cmd[2]) {
                    Some(member) => Value::Int(zset.rank(member)),
                    None => Value::Nil,
                },
                EntryValue::Str(_) => wrong_type(),
            };
        }

        if name.eq_ignore_ascii_case(b"zquery") && cmd.len() == 6 {
            let Some(score) = parse_score(&cmd[2]) else {
                return Value::error(ERR_BAD_ARG, "score is not a valid number");
            };
            let Some(offset) = parse_i64(&cmd[4]) else {
                return Value::error(ERR_BAD_ARG, "offset is not an integer");
            };
            let Some(limit) = parse_i64(&cmd[5]) else {
                return Value::error(ERR_BAD_ARG, "limit is not an integer");
            };
            if limit < 0 {
                return Value::error(ERR_BAD_ARG, "limit must not be negative");
            }

            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Arr(Vec::new());
            };
            return match &self.nodes[id].value {
                EntryValue::ZSet(zset) => query_zset(zset, score, &cmd[3], offset, limit as u64),
                EntryValue::Str(_) => wrong_type(),
            };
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

fn wrong_type() -> Value {
    Value::error(
        ERR_WRONGTYPE,
        "operation against a key holding the wrong kind of value",
    )
}

fn parse_score(bytes: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let score: f64 = text.parse().ok()?;
    (!score.is_nan()).then_some(score)
}

fn parse_i64(bytes: &[u8]) -> Option<i64> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn query_zset(zset: &ZSet, score: f64, name: &[u8], offset: i64, limit: u64) -> Value {
    let mut items = Vec::new();
    let mut cur = zset.seek_ge(score, name);

    if let Some(id) = cur {
        cur = zset.offset(id, offset);
    }

    let mut count = 0u64;
    while let Some(id) = cur {
        if count >= limit {
            break;
        }
        items.push(Value::Str(zset.name(id).to_vec()));
        items.push(Value::Dbl(zset.score(id)));
        cur = zset.offset(id, 1);
        count += 1;
    }

    Value::Arr(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::ERR_WRONGTYPE;

    fn cmd(parts: &[&[u8]]) -> Vec<Vec<u8>> {
        parts.iter().map(|part| part.to_vec()).collect()
    }

    fn strings(items: &[Value]) -> Vec<String> {
        items
            .iter()
            .filter_map(|value| match value {
                Value::Str(bytes) => Some(String::from_utf8(bytes.clone()).unwrap()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn zadd_zscore_zrem() {
        let mut db = Db::new();
        assert_eq!(
            db.execute(&cmd(&[b"zadd", b"z", b"1.5", b"a"])),
            Value::Int(1)
        );
        assert_eq!(
            db.execute(&cmd(&[b"zadd", b"z", b"1.5", b"a"])),
            Value::Int(0)
        );
        assert_eq!(db.execute(&cmd(&[b"zscore", b"z", b"a"])), Value::Dbl(1.5));
        assert_eq!(db.execute(&cmd(&[b"zrem", b"z", b"a"])), Value::Int(1));
        assert_eq!(db.execute(&cmd(&[b"zrem", b"z", b"a"])), Value::Int(0));
        assert_eq!(db.execute(&cmd(&[b"dbsize"])), Value::Int(0));
    }

    #[test]
    fn zquery_returns_name_score_pairs() {
        let mut db = Db::new();
        for (name, score) in [(b"a".as_slice(), b"1"), (b"b", b"2"), (b"c", b"3")] {
            db.execute(&cmd(&[b"zadd", b"z", score, name]));
        }

        let Value::Arr(items) = db.execute(&cmd(&[b"zquery", b"z", b"1", b"", b"0", b"10"])) else {
            panic!("expected array");
        };
        assert_eq!(strings(&items), vec!["a", "b", "c"]);
        assert_eq!(items[1], Value::Dbl(1.0));

        let Value::Arr(items) = db.execute(&cmd(&[b"zquery", b"z", b"1", b"", b"1", b"1"])) else {
            panic!("expected array");
        };
        assert_eq!(strings(&items), vec!["b"]);
    }

    #[test]
    fn zrank_is_zero_based() {
        let mut db = Db::new();
        for (name, score) in [(b"a".as_slice(), b"1"), (b"b", b"2"), (b"c", b"3")] {
            db.execute(&cmd(&[b"zadd", b"z", score, name]));
        }
        assert_eq!(db.execute(&cmd(&[b"zrank", b"z", b"b"])), Value::Int(1));
        assert_eq!(db.execute(&cmd(&[b"zrank", b"z", b"nope"])), Value::Nil);
    }

    #[test]
    fn wrong_type_is_an_error() {
        let mut db = Db::new();
        db.execute(&cmd(&[b"set", b"k", b"v"]));
        let reply = db.execute(&cmd(&[b"zadd", b"k", b"1", b"a"]));
        assert!(matches!(
            reply,
            Value::Err {
                code: ERR_WRONGTYPE,
                ..
            }
        ));

        db.execute(&cmd(&[b"zadd", b"z", b"1", b"a"]));
        let reply = db.execute(&cmd(&[b"get", b"z"]));
        assert!(matches!(
            reply,
            Value::Err {
                code: ERR_WRONGTYPE,
                ..
            }
        ));
    }

    #[test]
    fn invalid_scores_are_rejected() {
        let mut db = Db::new();
        for score in [b"nan".as_slice(), b"not-a-number", b""] {
            assert!(matches!(
                db.execute(&cmd(&[b"zadd", b"z", score, b"a"])),
                Value::Err { .. }
            ));
        }
    }
}
