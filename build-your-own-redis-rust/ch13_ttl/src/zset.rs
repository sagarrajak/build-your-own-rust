//! A sorted set with two indexes over one arena.
//!
//! Each `ZNode` contains both an `HNode` and an `AvlNode`. The hashtable gives
//! O(1) point lookup by name; the AVL tree gives ordered iteration plus
//! O(log N) rank and offset queries. No node data is copied between indexes.

use crate::avl::{AvlNode, AvlNodeAccess, AvlTree};
use crate::hashtable::{HMap, HashLink, HashNode, hash_bytes};

pub struct ZNode {
    pub score: f64,
    pub name: Vec<u8>,
    pub hash: HashLink,
    pub avl: AvlNode,
}

impl ZNode {
    fn new(name: Vec<u8>, score: f64) -> Self {
        let hash = HashLink::new(hash_bytes(&name));
        Self {
            score,
            name,
            hash,
            avl: AvlNode::new(),
        }
    }
}

impl Default for ZNode {
    fn default() -> Self {
        Self {
            score: 0.0,
            name: Vec::new(),
            hash: HashLink::default(),
            avl: AvlNode::default(),
        }
    }
}

impl HashNode for ZNode {
    fn hash_link(&self) -> &HashLink {
        &self.hash
    }

    fn hash_link_mut(&mut self) -> &mut HashLink {
        &mut self.hash
    }
}

impl AvlNodeAccess for ZNode {
    fn avl(&self) -> &AvlNode {
        &self.avl
    }

    fn avl_mut(&mut self) -> &mut AvlNode {
        &mut self.avl
    }
}

#[derive(Default)]
pub struct ZSet {
    nodes: Vec<ZNode>,
    free: Vec<usize>,
    by_name: HMap,
    tree: AvlTree,
}

impl ZSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Point lookup by name.
    pub fn lookup(&mut self, name: &[u8]) -> Option<usize> {
        let hcode = hash_bytes(name);
        self.by_name
            .lookup(&mut self.nodes, hcode, |node| node.name.as_slice() == name)
    }

    /// Insert or update by name. Returns true if the member is new.
    pub fn insert(&mut self, name: &[u8], score: f64) -> bool {
        if let Some(id) = self.lookup(name) {
            // Changing the score changes the sort position, so detach and
            // reinsert the same node instead of trying to repair links in place.
            self.tree.delete(&mut self.nodes, id);
            self.nodes[id].score = score;
            self.tree.insert(&mut self.nodes, id, zless);
            return false;
        }

        let node = ZNode::new(name.to_vec(), score);
        let id = if let Some(id) = self.free.pop() {
            self.nodes[id] = node;
            id
        } else {
            self.nodes.push(node);
            self.nodes.len() - 1
        };
        self.by_name.insert(&mut self.nodes, id);
        self.tree.insert(&mut self.nodes, id, zless);
        true
    }

    pub fn delete(&mut self, id: usize) -> bool {
        if !self.by_name.delete_id(&mut self.nodes, id) {
            return false;
        }
        self.tree.delete(&mut self.nodes, id);
        self.nodes[id] = ZNode::default();
        self.free.push(id);
        true
    }

    pub fn score(&self, id: usize) -> f64 {
        self.nodes[id].score
    }

    pub fn name(&self, id: usize) -> &[u8] {
        &self.nodes[id].name
    }

    /// First node whose (score, name) is >= the query.
    pub fn seek_ge(&self, score: f64, name: &[u8]) -> Option<usize> {
        let mut found = None;
        let mut cur = self.tree.root();

        while let Some(id) = cur {
            let node = &self.nodes[id];
            let before_query =
                node.score < score || (node.score == score && node.name.as_slice() < name);
            if before_query {
                cur = node.avl.right;
            } else {
                found = Some(id);
                cur = node.avl.left;
            }
        }
        found
    }

    pub fn offset(&self, id: usize, offset: i64) -> Option<usize> {
        self.tree.offset(&self.nodes, id, offset)
    }

    pub fn rank(&self, id: usize) -> i64 {
        self.tree.rank(&self.nodes, id)
    }

    /// Iterate the whole set in sort order, for tests and `keys`-style output.
    pub fn iter_all(&self) -> Vec<(Vec<u8>, f64)> {
        let mut out = Vec::new();
        let mut cur = self.seek_ge(f64::NEG_INFINITY, b"");
        while let Some(id) = cur {
            out.push((self.name(id).to_vec(), self.score(id)));
            cur = self.offset(id, 1);
        }
        out
    }
}

fn zless(a: &ZNode, b: &ZNode) -> bool {
    if a.score != b.score {
        a.score < b.score
    } else {
        a.name < b.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(zset: &ZSet) -> Vec<(String, f64)> {
        zset.iter_all()
            .into_iter()
            .map(|(name, score)| (String::from_utf8(name).unwrap(), score))
            .collect()
    }

    #[test]
    fn inserts_and_updates_in_score_order() {
        let mut zset = ZSet::new();
        assert!(zset.insert(b"a", 1.0));
        assert!(zset.insert(b"b", 2.0));
        assert!(zset.insert(b"c", 3.0));

        assert_eq!(
            ordered(&zset),
            vec![("a".into(), 1.0), ("b".into(), 2.0), ("c".into(), 3.0)]
        );

        assert!(!zset.insert(b"b", 0.0));
        assert_eq!(
            ordered(&zset),
            vec![("b".into(), 0.0), ("a".into(), 1.0), ("c".into(), 3.0)]
        );
    }

    #[test]
    fn equal_scores_are_ordered_by_name() {
        let mut zset = ZSet::new();
        for name in [b"c".as_slice(), b"a", b"b"] {
            zset.insert(name, 7.0);
        }
        assert_eq!(
            ordered(&zset),
            vec![("a".into(), 7.0), ("b".into(), 7.0), ("c".into(), 7.0)]
        );
    }

    #[test]
    fn lookup_and_delete() {
        let mut zset = ZSet::new();
        zset.insert(b"a", 1.0);
        let id = zset.lookup(b"a").unwrap();
        assert_eq!(zset.score(id), 1.0);
        assert!(zset.delete(id));
        assert!(zset.is_empty());
        assert!(zset.lookup(b"a").is_none());
        assert!(!zset.delete(id));
    }

    #[test]
    fn seek_rank_and_offset() {
        let mut zset = ZSet::new();
        for i in 0..20 {
            zset.insert(format!("n{i:02}").as_bytes(), i as f64);
        }

        let first = zset.seek_ge(f64::NEG_INFINITY, b"").unwrap();
        assert_eq!(zset.name(first), b"n00");

        let ten = zset.seek_ge(10.0, b"").unwrap();
        assert_eq!(zset.rank(ten), 10);
        assert_eq!(zset.name(zset.offset(ten, -5).unwrap()), b"n05");
        assert_eq!(zset.name(zset.offset(ten, 5).unwrap()), b"n15");
        assert!(zset.offset(first, -1).is_none());

        let after = zset.seek_ge(10.0, b"n10").unwrap();
        assert_eq!(zset.rank(after), 10);
        let next = zset.seek_ge(10.0, b"n11").unwrap();
        assert_eq!(zset.rank(next), 11);
    }

    #[test]
    fn randomized_vs_sorted_vector() {
        let mut zset = ZSet::new();
        let mut reference: Vec<(f64, Vec<u8>)> = Vec::new();
        let mut rng = 0xdead_beef_cafe_babeu64;

        for _ in 0..1000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;

            let name = format!("m{:03}", rng % 100).into_bytes();
            let score = ((rng >> 8) % 50) as f64;

            if rng & 1 == 0 {
                zset.insert(&name, score);
                reference.retain(|(_, existing)| existing != &name);
                reference.push((score, name));
                reference
                    .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then_with(|| a.1.cmp(&b.1)));
            } else if let Some(id) = zset.lookup(&name) {
                zset.delete(id);
                reference.retain(|(_, existing)| existing != &name);
            }

            assert_eq!(zset.len(), reference.len());
        }

        let actual = zset.iter_all();
        assert_eq!(actual.len(), reference.len());
        for ((name, score), (expected_score, expected_name)) in actual.iter().zip(reference.iter())
        {
            assert_eq!(name, expected_name);
            assert_eq!(score, expected_score);
        }
    }
}
