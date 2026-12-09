//! Arena-based AVL tree.
//!
//! `AvlTree` owns no data. It stores the root index and operates on nodes
//! supplied by the caller through [`AvlNodeAccess`]. That is what lets a zset
//! node be indexed by both a hashtable and a tree without copying it.

/// Links and auxiliary data embedded in a data node.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AvlNode {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub parent: Option<usize>,
    pub height: u32,
    pub cnt: u32,
}

impl AvlNode {
    /// A fresh node has height 1 and subtree size 1.
    pub fn new() -> Self {
        Self {
            left: None,
            right: None,
            parent: None,
            height: 1,
            cnt: 1,
        }
    }

    pub fn init(&mut self) {
        *self = Self::new();
    }
}

/// Access the AVL metadata of an arena element.
pub trait AvlNodeAccess {
    fn avl(&self) -> &AvlNode;
    fn avl_mut(&mut self) -> &mut AvlNode;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AvlTree {
    root: Option<usize>,
}

impl AvlTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn root(&self) -> Option<usize> {
        self.root
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// Insert a node. `less(a, b)` must define a strict total order.
    pub fn insert<N: AvlNodeAccess>(
        &mut self,
        nodes: &mut [N],
        id: usize,
        less: impl Fn(&N, &N) -> bool,
    ) {
        nodes[id].avl_mut().init();

        let mut parent = None;
        let mut from = self.root;
        while let Some(cur) = from {
            parent = Some(cur);
            from = if less(&nodes[id], &nodes[cur]) {
                nodes[cur].avl().left
            } else {
                nodes[cur].avl().right
            };
        }

        nodes[id].avl_mut().parent = parent;
        match parent {
            None => self.root = Some(id),
            Some(parent_id) => {
                if less(&nodes[id], &nodes[parent_id]) {
                    nodes[parent_id].avl_mut().left = Some(id);
                } else {
                    nodes[parent_id].avl_mut().right = Some(id);
                }
            }
        }

        self.root = fix_from(nodes, id);
    }

    /// Detach `id` from the tree. The caller is responsible for dropping or
    /// reusing the arena slot afterwards.
    pub fn delete<N: AvlNodeAccess>(&mut self, nodes: &mut [N], id: usize) {
        let left = nodes[id].avl().left;
        let right = nodes[id].avl().right;

        if left.is_none() || right.is_none() {
            self.root = delete_easy(nodes, id);
            return;
        }

        // Find the successor: the leftmost node of the right subtree.
        let mut victim = right.unwrap();
        while let Some(left_id) = nodes[victim].avl().left {
            victim = left_id;
        }

        // Detaching the successor rebalances the tree and updates the heights
        // of every ancestor, including `id`.
        let root = delete_easy(nodes, victim);

        // The successor replaces the deleted node. Its links and updated
        // auxiliary data are copied from `id`.
        let replacement = *nodes[id].avl();
        *nodes[victim].avl_mut() = replacement;

        if let Some(left_id) = nodes[victim].avl().left {
            nodes[left_id].avl_mut().parent = Some(victim);
        }
        if let Some(right_id) = nodes[victim].avl().right {
            nodes[right_id].avl_mut().parent = Some(victim);
        }

        match replacement.parent {
            Some(parent_id) => {
                if nodes[parent_id].avl().left == Some(id) {
                    nodes[parent_id].avl_mut().left = Some(victim);
                } else {
                    nodes[parent_id].avl_mut().right = Some(victim);
                }
                self.root = root;
            }
            None => self.root = Some(victim),
        }
    }

    /// Offset by signed rank difference. O(log N) regardless of the offset.
    pub fn offset<N: AvlNodeAccess>(
        &self,
        nodes: &[N],
        start: usize,
        offset: i64,
    ) -> Option<usize> {
        let mut node = start;
        let mut pos: i64 = 0;

        while pos != offset {
            let left = nodes[node].avl().left;
            let right = nodes[node].avl().right;
            let left_cnt = cnt(nodes, left) as i64;
            let right_cnt = cnt(nodes, right) as i64;

            if pos < offset && pos + right_cnt >= offset {
                let next = right?;
                pos += cnt(nodes, nodes[next].avl().left) as i64 + 1;
                node = next;
            } else if pos > offset && pos - left_cnt <= offset {
                let next = left?;
                pos -= cnt(nodes, nodes[next].avl().right) as i64 + 1;
                node = next;
            } else {
                let parent = nodes[node].avl().parent?;
                if nodes[parent].avl().right == Some(node) {
                    pos -= left_cnt + 1;
                } else {
                    pos += right_cnt + 1;
                }
                node = parent;
            }
        }

        Some(node)
    }

    /// Zero-based rank of a node in sorted order.
    pub fn rank<N: AvlNodeAccess>(&self, nodes: &[N], id: usize) -> i64 {
        let mut rank = cnt(nodes, nodes[id].avl().left) as i64;
        let mut node = id;

        while let Some(parent) = nodes[node].avl().parent {
            if nodes[parent].avl().right == Some(node) {
                rank += cnt(nodes, nodes[parent].avl().left) as i64 + 1;
            }
            node = parent;
        }
        rank
    }

    pub fn successor<N: AvlNodeAccess>(&self, nodes: &[N], id: usize) -> Option<usize> {
        if let Some(mut node) = nodes[id].avl().right {
            while let Some(left) = nodes[node].avl().left {
                node = left;
            }
            return Some(node);
        }

        let mut node = id;
        while let Some(parent) = nodes[node].avl().parent {
            if nodes[parent].avl().left == Some(node) {
                return Some(parent);
            }
            node = parent;
        }
        None
    }

    pub fn predecessor<N: AvlNodeAccess>(&self, nodes: &[N], id: usize) -> Option<usize> {
        if let Some(mut node) = nodes[id].avl().left {
            while let Some(right) = nodes[node].avl().right {
                node = right;
            }
            return Some(node);
        }

        let mut node = id;
        while let Some(parent) = nodes[node].avl().parent {
            if nodes[parent].avl().right == Some(node) {
                return Some(parent);
            }
            node = parent;
        }
        None
    }
}

fn height<N: AvlNodeAccess>(nodes: &[N], id: Option<usize>) -> u32 {
    id.map_or(0, |id| nodes[id].avl().height)
}

fn cnt<N: AvlNodeAccess>(nodes: &[N], id: Option<usize>) -> u32 {
    id.map_or(0, |id| nodes[id].avl().cnt)
}

fn update<N: AvlNodeAccess>(nodes: &mut [N], id: usize) {
    let left = nodes[id].avl().left;
    let right = nodes[id].avl().right;
    let height = 1 + height(nodes, left).max(height(nodes, right));
    let cnt = 1 + cnt(nodes, left) + cnt(nodes, right);

    let node = nodes[id].avl_mut();
    node.height = height;
    node.cnt = cnt;
}

fn rotate_left<N: AvlNodeAccess>(nodes: &mut [N], id: usize) -> usize {
    let parent = nodes[id].avl().parent;
    let new_root = nodes[id]
        .avl()
        .right
        .expect("rotate left without right child");
    let inner = nodes[new_root].avl().left;

    nodes[id].avl_mut().right = inner;
    if let Some(inner_id) = inner {
        nodes[inner_id].avl_mut().parent = Some(id);
    }

    nodes[new_root].avl_mut().parent = parent;
    nodes[new_root].avl_mut().left = Some(id);
    nodes[id].avl_mut().parent = Some(new_root);

    update(nodes, id);
    update(nodes, new_root);
    new_root
}

fn rotate_right<N: AvlNodeAccess>(nodes: &mut [N], id: usize) -> usize {
    let parent = nodes[id].avl().parent;
    let new_root = nodes[id]
        .avl()
        .left
        .expect("rotate right without left child");
    let inner = nodes[new_root].avl().right;

    nodes[id].avl_mut().left = inner;
    if let Some(inner_id) = inner {
        nodes[inner_id].avl_mut().parent = Some(id);
    }

    nodes[new_root].avl_mut().parent = parent;
    nodes[new_root].avl_mut().right = Some(id);
    nodes[id].avl_mut().parent = Some(new_root);

    update(nodes, id);
    update(nodes, new_root);
    new_root
}

fn fix_left<N: AvlNodeAccess>(nodes: &mut [N], id: usize) -> usize {
    let left = nodes[id].avl().left.expect("left subtree missing");
    let left_left = nodes[left].avl().left;
    let left_right = nodes[left].avl().right;

    if height(nodes, left_left) < height(nodes, left_right) {
        let new_left = rotate_left(nodes, left);
        nodes[id].avl_mut().left = Some(new_left);
    }
    rotate_right(nodes, id)
}

fn fix_right<N: AvlNodeAccess>(nodes: &mut [N], id: usize) -> usize {
    let right = nodes[id].avl().right.expect("right subtree missing");
    let right_left = nodes[right].avl().left;
    let right_right = nodes[right].avl().right;

    if height(nodes, right_right) < height(nodes, right_left) {
        let new_right = rotate_right(nodes, right);
        nodes[id].avl_mut().right = Some(new_right);
    }
    rotate_left(nodes, id)
}

/// Propagate height/count updates from `id` to the root, restoring the AVL
/// invariant on the way. Returns the new root of the whole tree.
fn fix_from<N: AvlNodeAccess>(nodes: &mut [N], mut id: usize) -> Option<usize> {
    loop {
        let parent = nodes[id].avl().parent;
        update(nodes, id);

        let left_height = height(nodes, nodes[id].avl().left);
        let right_height = height(nodes, nodes[id].avl().right);
        let new_subtree = if left_height == right_height + 2 {
            fix_left(nodes, id)
        } else if right_height == left_height + 2 {
            fix_right(nodes, id)
        } else {
            id
        };

        match parent {
            Some(parent_id) => {
                if nodes[parent_id].avl().left == Some(id) {
                    nodes[parent_id].avl_mut().left = Some(new_subtree);
                } else {
                    nodes[parent_id].avl_mut().right = Some(new_subtree);
                }
                nodes[new_subtree].avl_mut().parent = Some(parent_id);
                id = parent_id;
            }
            None => {
                nodes[new_subtree].avl_mut().parent = None;
                return Some(new_subtree);
            }
        }
    }
}

/// Detach a node with at most one child, then rebalance its ancestors.
fn delete_easy<N: AvlNodeAccess>(nodes: &mut [N], id: usize) -> Option<usize> {
    let left = nodes[id].avl().left;
    let right = nodes[id].avl().right;
    debug_assert!(
        left.is_none() || right.is_none(),
        "delete_easy needs <= 1 child"
    );

    let child = left.or(right);
    let parent = nodes[id].avl().parent;

    if let Some(child_id) = child {
        nodes[child_id].avl_mut().parent = parent;
    }

    match parent {
        None => {
            nodes[id].avl_mut().init();
            child
        }
        Some(parent_id) => {
            if nodes[parent_id].avl().left == Some(id) {
                nodes[parent_id].avl_mut().left = child;
            } else {
                nodes[parent_id].avl_mut().right = child;
            }
            nodes[id].avl_mut().init();
            fix_from(nodes, parent_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashMap};

    #[derive(Debug)]
    struct TestNode {
        key: i64,
        avl: AvlNode,
    }

    impl TestNode {
        fn new(key: i64) -> Self {
            Self {
                key,
                avl: AvlNode::new(),
            }
        }
    }

    impl AvlNodeAccess for TestNode {
        fn avl(&self) -> &AvlNode {
            &self.avl
        }

        fn avl_mut(&mut self) -> &mut AvlNode {
            &mut self.avl
        }
    }

    fn less(a: &TestNode, b: &TestNode) -> bool {
        a.key < b.key
    }

    fn insert(tree: &mut AvlTree, nodes: &mut Vec<TestNode>, key: i64) -> usize {
        let id = nodes.len();
        nodes.push(TestNode::new(key));
        tree.insert(nodes, id, less);
        id
    }

    fn inorder(tree: &AvlTree, nodes: &[TestNode]) -> Vec<i64> {
        let mut out = Vec::new();
        fn walk(nodes: &[TestNode], id: Option<usize>, out: &mut Vec<i64>) {
            let Some(id) = id else { return };
            walk(nodes, nodes[id].avl.left, out);
            out.push(nodes[id].key);
            walk(nodes, nodes[id].avl.right, out);
        }
        walk(nodes, tree.root(), &mut out);
        out
    }

    fn check_invariants(tree: &AvlTree, nodes: &[TestNode]) {
        fn walk(
            nodes: &[TestNode],
            id: Option<usize>,
            parent: Option<usize>,
            lo: Option<i64>,
            hi: Option<i64>,
        ) -> (u32, u32, bool) {
            let Some(id) = id else { return (0, 0, true) };
            let node = &nodes[id];
            let key = node.key;
            assert_eq!(node.avl.parent, parent, "bad parent link at {key}");
            assert!(lo.is_none_or(|lo| key > lo), "order violation at {key}");
            assert!(hi.is_none_or(|hi| key < hi), "order violation at {key}");

            let (lh, lc, lok) = walk(nodes, node.avl.left, Some(id), lo, Some(key));
            let (rh, rc, rok) = walk(nodes, node.avl.right, Some(id), Some(key), hi);
            assert!(lok && rok);
            assert_eq!(node.avl.height, 1 + lh.max(rh), "bad height at {key}");
            assert_eq!(node.avl.cnt, 1 + lc + rc, "bad count at {key}");
            assert!(
                lh.abs_diff(rh) <= 1,
                "unbalanced at {key}: left={lh} right={rh}"
            );
            (node.avl.height, node.avl.cnt, true)
        }

        walk(nodes, tree.root(), None, None, None);
    }

    #[test]
    fn inserts_in_order() {
        let mut tree = AvlTree::new();
        let mut nodes = Vec::new();
        let mut ids = Vec::new();

        for key in 0..100 {
            ids.push(insert(&mut tree, &mut nodes, key));
        }

        check_invariants(&tree, &nodes);
        assert_eq!(inorder(&tree, &nodes), (0..100).collect::<Vec<_>>());
        assert!(nodes[tree.root().unwrap()].avl.height <= 8);

        for (rank, &id) in ids.iter().enumerate() {
            assert_eq!(tree.rank(&nodes, id), rank as i64);
        }

        for offset in -50..=49 {
            let found = tree.offset(&nodes, ids[50], offset).unwrap();
            assert_eq!(nodes[found].key, 50 + offset);
        }
    }

    #[test]
    fn offsets_out_of_bounds_return_none() {
        let mut tree = AvlTree::new();
        let mut nodes = Vec::new();
        let ids: Vec<usize> = (0..10)
            .map(|key| insert(&mut tree, &mut nodes, key))
            .collect();

        assert!(tree.offset(&nodes, ids[0], -1).is_none());
        assert!(tree.offset(&nodes, ids[9], 1).is_none());
        assert_eq!(tree.offset(&nodes, ids[0], 9), Some(ids[9]));
        assert_eq!(tree.offset(&nodes, ids[9], -9), Some(ids[0]));
    }

    #[test]
    fn deletes_every_position() {
        for victim in 0..100 {
            let mut tree = AvlTree::new();
            let mut nodes = Vec::new();
            let mut ids = Vec::new();
            for key in 0..100 {
                ids.push(insert(&mut tree, &mut nodes, key));
            }

            tree.delete(&mut nodes, ids[victim]);
            check_invariants(&tree, &nodes);

            let expected: Vec<i64> = (0..100i64).filter(|&key| key != victim as i64).collect();
            assert_eq!(inorder(&tree, &nodes), expected);
        }
    }

    #[test]
    fn randomized_operations_match_btreeset() {
        let mut tree = AvlTree::new();
        let mut nodes: Vec<TestNode> = Vec::new();
        let mut ids: HashMap<i64, usize> = HashMap::new();
        let mut reference = BTreeSet::new();
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;

        for step in 0..4000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let key = (rng % 500) as i64;

            if rng & 1 == 0 {
                if let std::collections::hash_map::Entry::Vacant(entry) = ids.entry(key) {
                    let id = insert(&mut tree, &mut nodes, key);
                    entry.insert(id);
                    reference.insert(key);
                }
            } else if let Some(id) = ids.remove(&key) {
                tree.delete(&mut nodes, id);
                reference.remove(&key);
            }

            if step % 97 == 0 {
                check_invariants(&tree, &nodes);
                assert_eq!(
                    inorder(&tree, &nodes),
                    reference.iter().copied().collect::<Vec<_>>()
                );
            }
        }

        check_invariants(&tree, &nodes);
        assert_eq!(
            inorder(&tree, &nodes),
            reference.iter().copied().collect::<Vec<_>>()
        );
    }

    #[test]
    fn successor_and_predecessor() {
        let mut tree = AvlTree::new();
        let mut nodes = Vec::new();
        let ids: Vec<usize> = (0..20)
            .map(|key| insert(&mut tree, &mut nodes, key))
            .collect();

        for i in 0..19 {
            assert_eq!(tree.successor(&nodes, ids[i]), Some(ids[i + 1]));
            assert_eq!(tree.predecessor(&nodes, ids[i + 1]), Some(ids[i]));
        }
        assert_eq!(tree.successor(&nodes, ids[19]), None);
        assert_eq!(tree.predecessor(&nodes, ids[0]), None);
    }
}
