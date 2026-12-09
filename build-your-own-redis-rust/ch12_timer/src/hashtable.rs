//! Chapter 08: the book's chaining hashtable with progressive rehashing.
//!
//! The C version stores intrusive `HNode`s inside the data. Rust does not need
//! (or want) `container_of` pointers here, so nodes live in a caller-owned
//! arena and the table stores `usize` indices. The important properties are
//! unchanged:
//!
//! - one copy of each node, referenced by both the hashtable and other indexes;
//! - O(1) insertion and deletion once a node is found;
//! - rehashing does a bounded amount of work per operation.

/// Hash metadata embedded in every node the table can store.
#[derive(Debug, Default, Clone, Copy)]
pub struct HashLink {
    pub hcode: u64,
    pub next: Option<usize>,
}

impl HashLink {
    pub fn new(hcode: u64) -> Self {
        Self { hcode, next: None }
    }
}

/// A node that can be linked into an [`HMap`].
pub trait HashNode {
    fn hash_link(&self) -> &HashLink;
    fn hash_link_mut(&mut self) -> &mut HashLink;
}

/// Chaining tables tolerate a load factor well above 1 because each bucket is
/// a list. The book uses 8.
const MAX_LOAD_FACTOR: usize = 8;
const REHASH_WORK: usize = 128;

/// FNV-1a. A hashtable hash, not a cryptographic hash.
pub fn hash_bytes(data: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[derive(Default)]
struct HTab {
    buckets: Vec<Option<usize>>,
    mask: usize,
    size: usize,
}

impl HTab {
    fn init(n: usize) -> Self {
        assert!(n.is_power_of_two(), "table size must be a power of two");
        Self {
            buckets: vec![None; n],
            mask: n - 1,
            size: 0,
        }
    }

    fn is_empty(&self) -> bool {
        self.buckets.is_empty()
    }
}

/// Resizable chaining hashtable. It never allocates a node; it only allocates
/// and migrates its bucket arrays.
#[derive(Default)]
pub struct HMap {
    newer: HTab,
    older: HTab,
    migrate_pos: usize,
}

impl HMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.newer.size + self.older.size
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn insert<N: HashNode>(&mut self, nodes: &mut [N], id: usize) {
        if self.newer.is_empty() {
            self.newer = HTab::init(4);
        }

        self.insert_into_newer(nodes, id);

        if self.older.is_empty() {
            let threshold = (self.newer.mask + 1) * MAX_LOAD_FACTOR;
            if self.newer.size >= threshold {
                self.trigger_rehashing();
            }
        }

        self.help_rehashing(nodes);
    }

    fn insert_into_newer<N: HashNode>(&mut self, nodes: &mut [N], id: usize) {
        let hcode = nodes[id].hash_link().hcode;
        let pos = (hcode as usize) & self.newer.mask;
        let next = self.newer.buckets[pos];
        nodes[id].hash_link_mut().next = next;
        self.newer.buckets[pos] = Some(id);
        self.newer.size += 1;
    }

    fn trigger_rehashing(&mut self) {
        self.older = std::mem::take(&mut self.newer);
        self.newer = HTab::init((self.older.mask + 1) * 2);
        self.migrate_pos = 0;
    }

    /// Look up a node by hash and predicate. `&mut self` is required because a
    /// lookup may also perform a slice of rehashing work.
    pub fn lookup<N: HashNode>(
        &mut self,
        nodes: &mut [N],
        hcode: u64,
        eq: impl Fn(&N) -> bool,
    ) -> Option<usize> {
        self.help_rehashing(nodes);

        lookup_in(&self.newer, nodes, hcode, &eq)
            .or_else(|| lookup_in(&self.older, nodes, hcode, &eq))
    }

    /// Remove a node by key.
    pub fn delete<N: HashNode>(
        &mut self,
        nodes: &mut [N],
        hcode: u64,
        eq: impl Fn(&N) -> bool,
    ) -> Option<usize> {
        let id = self.lookup(nodes, hcode, eq)?;
        self.delete_id(nodes, id).then_some(id)
    }

    /// Remove a node when the caller already has its id (the zset needs this).
    pub fn delete_id<N: HashNode>(&mut self, nodes: &mut [N], id: usize) -> bool {
        self.help_rehashing(nodes);
        let hcode = nodes[id].hash_link().hcode;
        unlink_from(&mut self.newer, nodes, id, hcode)
            || unlink_from(&mut self.older, nodes, id, hcode)
    }

    pub fn foreach<N: HashNode>(&self, nodes: &[N], mut f: impl FnMut(usize, &N)) {
        for tab in [&self.newer, &self.older] {
            if tab.is_empty() {
                continue;
            }
            for &head in &tab.buckets {
                let mut cur = head;
                while let Some(id) = cur {
                    let node = &nodes[id];
                    f(id, node);
                    cur = node.hash_link().next;
                }
            }
        }
    }

    fn help_rehashing<N: HashNode>(&mut self, nodes: &mut [N]) {
        if self.older.is_empty() {
            return;
        }

        let mut nwork = 0;
        while nwork < REHASH_WORK && self.older.size > 0 {
            if self.migrate_pos > self.older.mask {
                break;
            }

            let pos = self.migrate_pos;
            let Some(id) = self.older.buckets[pos] else {
                self.migrate_pos += 1;
                continue;
            };

            // Pop the head of the old bucket and push it into the new table.
            self.older.buckets[pos] = nodes[id].hash_link().next;
            self.older.size -= 1;
            self.insert_into_newer(nodes, id);
            nwork += 1;
        }

        if self.older.size == 0 && !self.older.is_empty() {
            self.older = HTab::default();
        }
    }
}

fn lookup_in<N: HashNode>(
    tab: &HTab,
    nodes: &[N],
    hcode: u64,
    eq: &impl Fn(&N) -> bool,
) -> Option<usize> {
    if tab.is_empty() {
        return None;
    }

    let pos = (hcode as usize) & tab.mask;
    let mut cur = tab.buckets[pos];
    while let Some(id) = cur {
        let node = &nodes[id];
        if node.hash_link().hcode == hcode && eq(node) {
            return Some(id);
        }
        cur = node.hash_link().next;
    }
    None
}

fn unlink_from<N: HashNode>(tab: &mut HTab, nodes: &mut [N], id: usize, hcode: u64) -> bool {
    if tab.is_empty() {
        return false;
    }

    let pos = (hcode as usize) & tab.mask;
    let mut prev: Option<usize> = None;
    let mut cur = tab.buckets[pos];

    while let Some(node_id) = cur {
        if node_id == id {
            let next = nodes[id].hash_link().next;
            match prev {
                Some(prev_id) => nodes[prev_id].hash_link_mut().next = next,
                None => tab.buckets[pos] = next,
            }
            nodes[id].hash_link_mut().next = None;
            tab.size -= 1;
            return true;
        }
        prev = Some(node_id);
        cur = nodes[node_id].hash_link().next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Debug)]
    struct TestNode {
        key: Vec<u8>,
        hash: HashLink,
    }

    impl TestNode {
        fn new(key: &[u8]) -> Self {
            Self {
                key: key.to_vec(),
                hash: HashLink::new(hash_bytes(key)),
            }
        }
    }

    impl HashNode for TestNode {
        fn hash_link(&self) -> &HashLink {
            &self.hash
        }

        fn hash_link_mut(&mut self) -> &mut HashLink {
            &mut self.hash
        }
    }

    struct TestArena {
        nodes: Vec<TestNode>,
        free: Vec<usize>,
        by_key: HashMap<Vec<u8>, usize>,
    }

    impl TestArena {
        fn new() -> Self {
            Self {
                nodes: Vec::new(),
                free: Vec::new(),
                by_key: HashMap::new(),
            }
        }

        fn alloc(&mut self, key: &[u8]) -> usize {
            let node = TestNode::new(key);
            let id = if let Some(id) = self.free.pop() {
                self.nodes[id] = node;
                id
            } else {
                self.nodes.push(node);
                self.nodes.len() - 1
            };
            self.by_key.insert(key.to_vec(), id);
            id
        }
    }

    fn insert(arena: &mut TestArena, map: &mut HMap, key: &[u8]) -> usize {
        let id = arena.alloc(key);
        map.insert(&mut arena.nodes, id);
        id
    }

    fn lookup(map: &mut HMap, arena: &mut TestArena, key: &[u8]) -> Option<usize> {
        let hcode = hash_bytes(key);
        map.lookup(&mut arena.nodes, hcode, |node| node.key == key)
    }

    #[test]
    fn insert_lookup_delete() {
        let mut map = HMap::new();
        let mut arena = TestArena::new();

        for key in [b"a".as_slice(), b"b", b"c"] {
            insert(&mut arena, &mut map, key);
        }
        assert_eq!(map.len(), 3);

        for key in [b"a".as_slice(), b"b", b"c"] {
            let id = lookup(&mut map, &mut arena, key).unwrap();
            assert_eq!(arena.nodes[id].key, key);
        }

        let id = lookup(&mut map, &mut arena, b"b").unwrap();
        assert!(map.delete_id(&mut arena.nodes, id));
        assert_eq!(map.len(), 2);
        assert!(lookup(&mut map, &mut arena, b"b").is_none());
        assert_eq!(lookup(&mut map, &mut arena, b"a").unwrap(), 0);
    }

    #[test]
    fn triggers_and_finishes_progressive_rehashing() {
        let mut map = HMap::new();
        let mut arena = TestArena::new();

        for i in 0..1000u32 {
            insert(&mut arena, &mut map, format!("key-{i}").as_bytes());
        }

        assert_eq!(map.len(), 1000);
        for i in 0..1000u32 {
            let key = format!("key-{i}");
            assert!(lookup(&mut map, &mut arena, key.as_bytes()).is_some());
        }

        for i in 0..1000u32 {
            let key = format!("key-{i}");
            let id = lookup(&mut map, &mut arena, key.as_bytes()).unwrap();
            assert!(map.delete_id(&mut arena.nodes, id));
        }
        assert!(map.is_empty());
    }

    #[test]
    fn handles_artificial_collisions() {
        let mut map = HMap::new();
        let mut arena = TestArena::new();

        // Give every node the same hash on purpose.
        for i in 0..64u8 {
            let mut node = TestNode::new(&[i]);
            node.hash.hcode = 0;
            let id = arena.nodes.len();
            arena.nodes.push(node);
            map.insert(&mut arena.nodes, id);
        }

        for i in 0..64u8 {
            let id = map
                .lookup(&mut arena.nodes, 0, |node| node.key == [i])
                .unwrap();
            assert_eq!(arena.nodes[id].key, [i]);
        }
    }

    #[test]
    fn foreach_visits_every_node_once() {
        let mut map = HMap::new();
        let mut arena = TestArena::new();
        for i in 0..100u32 {
            insert(&mut arena, &mut map, format!("k{i}").as_bytes());
        }

        let mut seen = std::collections::HashSet::new();
        map.foreach(&arena.nodes, |id, node| {
            assert!(seen.insert(id));
            assert!(node.key.starts_with(b"k"));
        });
        assert_eq!(seen.len(), 100);
    }

    #[test]
    fn matches_a_reference_map_under_random_operations() {
        let mut map = HMap::new();
        let mut arena = TestArena::new();
        let mut reference: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut rng = 0x1234_5678_9abc_def0u64;

        for _ in 0..5000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let key = format!("key-{}", rng % 500).into_bytes();
            let op = rng % 3;

            if op == 0 {
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    reference.entry(key.clone())
                {
                    let id = insert(&mut arena, &mut map, &key);
                    entry.insert(id);
                }
            } else if op == 1 {
                if let Some(id) = lookup(&mut map, &mut arena, &key) {
                    assert!(map.delete_id(&mut arena.nodes, id));
                    reference.remove(&key);
                }
            } else {
                let found = lookup(&mut map, &mut arena, &key);
                assert_eq!(found.is_some(), reference.contains_key(&key));
            }
        }

        assert_eq!(map.len(), reference.len());
    }
}
