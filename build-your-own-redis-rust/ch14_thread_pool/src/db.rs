//! KV store with string and sorted-set values.
//!
//! The top-level `Entry` may hold either a string or a `ZSet`. A `ZSet` is
//! itself dual-indexed: by name (hashtable) and by (score, name) (AVL tree).

use crate::hashtable::{HMap, HashLink, HashNode, hash_bytes};
use crate::heap::MinHeap;
use crate::thread_pool::ThreadPool;
use crate::value::{ERR_BAD_ARG, ERR_UNKNOWN, ERR_WRONGTYPE, Value};
use crate::zset::ZSet;

const MAX_TIMER_WORKS: usize = 2000;
const LARGE_ZSET: usize = 1000;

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
    pub(crate) heap: MinHeap,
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
        self.heap.remove(id);
        let entry = std::mem::take(&mut self.nodes[id]);
        self.free.push(id);
        Some(entry)
    }

    pub fn execute(&mut self, cmd: &[Vec<u8>], now_ms: u64, pool: Option<&ThreadPool>) -> Value {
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
                self.heap.remove(id);
                self.nodes[id].value = EntryValue::Str(cmd[2].clone());
            } else {
                let id = self.alloc(Entry::new_str(cmd[1].clone(), cmd[2].clone()));
                self.map.insert(&mut self.nodes, id);
            }
            return Value::Nil;
        }

        if name.eq_ignore_ascii_case(b"expire") && cmd.len() == 3 {
            let Some(ttl_ms) = parse_i64(&cmd[2]) else {
                return Value::error(ERR_BAD_ARG, "ttl is not an integer");
            };
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Int(0);
            };
            if ttl_ms <= 0 {
                if let Some(entry) = self.remove_entry(id) {
                    dispose_entry(entry, pool, false);
                }
                return Value::Int(1);
            }
            self.heap.upsert(id, now_ms.saturating_add(ttl_ms as u64));
            return Value::Int(1);
        }

        if name.eq_ignore_ascii_case(b"ttl") && cmd.len() == 2 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Int(-2);
            };
            return match self.heap.expiration_of(id) {
                None => Value::Int(-1),
                Some(deadline) => {
                    let remaining = deadline.saturating_sub(now_ms);
                    Value::Int(remaining.min(i64::MAX as u64) as i64)
                }
            };
        }

        if name.eq_ignore_ascii_case(b"persist") && cmd.len() == 2 {
            let Some(id) = self.lookup_id(&cmd[1]) else {
                return Value::Int(0);
            };
            return Value::Int(if self.heap.remove(id) { 1 } else { 0 });
        }

        if name.eq_ignore_ascii_case(b"del") && cmd.len() == 2 {
            let removed = self.lookup_id(&cmd[1]).and_then(|id| self.remove_entry(id));
            let deleted = removed.is_some();
            if let Some(entry) = removed {
                dispose_entry(entry, pool, false);
            }
            return Value::Int(if deleted { 1 } else { 0 });
        }

        if name.eq_ignore_ascii_case(b"unlink") && cmd.len() == 2 {
            let removed = self.lookup_id(&cmd[1]).and_then(|id| self.remove_entry(id));
            let deleted = removed.is_some();
            if let Some(entry) = removed {
                // UNLINK always moves the destructor off the event loop.
                dispose_entry(entry, pool, true);
            }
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

            if remove_key && let Some(entry) = self.remove_entry(id) {
                dispose_entry(entry, pool, false);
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

    pub fn next_expiration(&self) -> Option<u64> {
        self.heap.peek().map(|item| item.expire_at_ms)
    }

    /// Delete expired keys, bounded so the event loop is never starved.
    pub fn process_timers(&mut self, now_ms: u64, pool: Option<&ThreadPool>) -> usize {
        let mut worked = 0;

        while worked < MAX_TIMER_WORKS {
            let Some(item) = self.heap.peek() else {
                break;
            };
            if item.expire_at_ms >= now_ms {
                break;
            }

            match self.remove_entry(item.entry_id) {
                Some(entry) => dispose_entry(entry, pool, false),
                None => {
                    // Stale heap entry: drop it so this loop can make progress.
                    self.heap.remove(item.entry_id);
                }
            }
            worked += 1;
        }

        worked
    }
}

/// Destroy a removed entry, optionally on a worker thread.
///
/// Dropping a large zset is O(N) and would stall the event loop, so it is
/// queued to the pool. Small objects stay synchronous to avoid context-switch
/// overhead.
fn dispose_entry(entry: Entry, pool: Option<&ThreadPool>, force_async: bool) {
    let large = match &entry.value {
        EntryValue::ZSet(zset) => zset.len() > LARGE_ZSET,
        EntryValue::Str(_) => false,
    };

    if (force_async || large)
        && let Some(pool) = pool
    {
        pool.queue(move || drop(entry));
        return;
    }

    drop(entry);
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

    const NOW: u64 = 1_000_000;

    fn cmd(parts: &[&[u8]]) -> Vec<Vec<u8>> {
        parts.iter().map(|part| part.to_vec()).collect()
    }

    fn run(db: &mut Db, parts: &[&[u8]]) -> Value {
        db.execute(&cmd(parts), NOW, None)
    }

    fn run_at(db: &mut Db, parts: &[&[u8]], now: u64) -> Value {
        db.execute(&cmd(parts), now, None)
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
        assert_eq!(run(&mut db, &[b"zadd", b"z", b"1.5", b"a"]), Value::Int(1));
        assert_eq!(run(&mut db, &[b"zadd", b"z", b"1.5", b"a"]), Value::Int(0));
        assert_eq!(run(&mut db, &[b"zscore", b"z", b"a"]), Value::Dbl(1.5));
        assert_eq!(run(&mut db, &[b"zrem", b"z", b"a"]), Value::Int(1));
        assert_eq!(run(&mut db, &[b"zrem", b"z", b"a"]), Value::Int(0));
        assert_eq!(run(&mut db, &[b"dbsize"]), Value::Int(0));
    }

    #[test]
    fn zquery_returns_name_score_pairs() {
        let mut db = Db::new();
        for (name, score) in [(b"a".as_slice(), b"1"), (b"b", b"2"), (b"c", b"3")] {
            run(&mut db, &[b"zadd", b"z", score, name]);
        }

        let Value::Arr(items) = run(&mut db, &[b"zquery", b"z", b"1", b"", b"0", b"10"]) else {
            panic!("expected array");
        };
        assert_eq!(strings(&items), vec!["a", "b", "c"]);
        assert_eq!(items[1], Value::Dbl(1.0));

        let Value::Arr(items) = run(&mut db, &[b"zquery", b"z", b"1", b"", b"1", b"1"]) else {
            panic!("expected array");
        };
        assert_eq!(strings(&items), vec!["b"]);
    }

    #[test]
    fn zrank_is_zero_based() {
        let mut db = Db::new();
        for (name, score) in [(b"a".as_slice(), b"1"), (b"b", b"2"), (b"c", b"3")] {
            run(&mut db, &[b"zadd", b"z", score, name]);
        }
        assert_eq!(run(&mut db, &[b"zrank", b"z", b"b"]), Value::Int(1));
        assert_eq!(run(&mut db, &[b"zrank", b"z", b"nope"]), Value::Nil);
    }

    #[test]
    fn wrong_type_is_an_error() {
        let mut db = Db::new();
        run(&mut db, &[b"set", b"k", b"v"]);
        let reply = run(&mut db, &[b"zadd", b"k", b"1", b"a"]);
        assert!(matches!(
            reply,
            Value::Err {
                code: ERR_WRONGTYPE,
                ..
            }
        ));

        run(&mut db, &[b"zadd", b"z", b"1", b"a"]);
        let reply = run(&mut db, &[b"get", b"z"]);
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
                run(&mut db, &[b"zadd", b"z", score, b"a"]),
                Value::Err { .. }
            ));
        }
    }

    #[test]
    fn expire_ttl_and_persist() {
        let mut db = Db::new();
        run_at(&mut db, &[b"set", b"k", b"v"], 1000);
        assert_eq!(
            run_at(&mut db, &[b"expire", b"k", b"500"], 1000),
            Value::Int(1)
        );
        assert_eq!(run_at(&mut db, &[b"ttl", b"k"], 1000), Value::Int(500));
        assert_eq!(run_at(&mut db, &[b"ttl", b"k"], 1200), Value::Int(300));

        assert_eq!(run_at(&mut db, &[b"persist", b"k"], 1200), Value::Int(1));
        assert_eq!(run_at(&mut db, &[b"ttl", b"k"], 1200), Value::Int(-1));
        assert_eq!(run_at(&mut db, &[b"persist", b"k"], 1200), Value::Int(0));

        assert_eq!(run_at(&mut db, &[b"ttl", b"missing"], 1200), Value::Int(-2));
        assert_eq!(
            run_at(&mut db, &[b"expire", b"missing", b"10"], 1200),
            Value::Int(0)
        );
    }

    #[test]
    fn expired_keys_are_deleted() {
        let mut db = Db::new();
        run_at(&mut db, &[b"set", b"k", b"v"], 1000);
        run_at(&mut db, &[b"expire", b"k", b"100"], 1000);

        assert_eq!(db.process_timers(1099, None), 0);
        assert_eq!(
            run_at(&mut db, &[b"get", b"k"], 1099),
            Value::Str(b"v".to_vec())
        );

        assert_eq!(db.process_timers(1101, None), 1);
        assert_eq!(run_at(&mut db, &[b"get", b"k"], 1101), Value::Nil);
        assert_eq!(run_at(&mut db, &[b"ttl", b"k"], 1101), Value::Int(-2));
        assert_eq!(run_at(&mut db, &[b"dbsize"], 1101), Value::Int(0));
    }

    #[test]
    fn set_clears_ttl() {
        let mut db = Db::new();
        run_at(&mut db, &[b"set", b"k", b"v"], 1000);
        run_at(&mut db, &[b"expire", b"k", b"100"], 1000);
        run_at(&mut db, &[b"set", b"k", b"v2"], 1000);
        assert_eq!(run_at(&mut db, &[b"ttl", b"k"], 1000), Value::Int(-1));
        assert_eq!(db.process_timers(2000, None), 0);
        assert_eq!(
            run_at(&mut db, &[b"get", b"k"], 2000),
            Value::Str(b"v2".to_vec())
        );
    }

    #[test]
    fn expire_zero_deletes_immediately() {
        let mut db = Db::new();
        run_at(&mut db, &[b"set", b"k", b"v"], 1000);
        assert_eq!(
            run_at(&mut db, &[b"expire", b"k", b"0"], 1000),
            Value::Int(1)
        );
        assert_eq!(run_at(&mut db, &[b"get", b"k"], 1000), Value::Nil);
    }

    #[test]
    fn deleting_a_key_removes_its_heap_entry() {
        let mut db = Db::new();
        run_at(&mut db, &[b"set", b"a", b"1"], 1000);
        run_at(&mut db, &[b"set", b"b", b"2"], 1000);
        run_at(&mut db, &[b"expire", b"a", b"100"], 1000);
        run_at(&mut db, &[b"expire", b"b", b"100"], 1000);

        assert_eq!(run_at(&mut db, &[b"del", b"a"], 1000), Value::Int(1));
        assert_eq!(db.next_expiration(), Some(1100));
        assert_eq!(db.process_timers(1101, None), 1);
        assert_eq!(run_at(&mut db, &[b"dbsize"], 1101), Value::Int(0));
    }

    #[test]
    fn unlink_removes_a_large_zset_via_the_pool() {
        let pool = ThreadPool::new(2);
        let mut db = Db::new();

        for i in 0..1500 {
            let name = format!("m{i}");
            assert_eq!(
                db.execute(
                    &cmd(&[b"zadd", b"z", b"1", name.as_bytes()]),
                    NOW,
                    Some(&pool)
                ),
                Value::Int(1)
            );
        }

        assert_eq!(
            db.execute(&cmd(&[b"unlink", b"z"]), NOW, Some(&pool)),
            Value::Int(1)
        );
        assert_eq!(
            db.execute(&cmd(&[b"dbsize"]), NOW, Some(&pool)),
            Value::Int(0)
        );
    }
}
