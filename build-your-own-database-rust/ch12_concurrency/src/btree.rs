//! The copy-on-write B+tree.
//!
//! The tree only knows about page numbers and a `PageManager`. All disk IO,
//! caching, and space reuse live behind that trait, which keeps the tree code
//! identical from the in-memory chapter to the durable one.

use std::collections::HashSet;
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::node::{HEADER, NodeBuilder, NodeRef, NodeType, split3};
use crate::page::{PAGE_SIZE, Page, PageId};

pub const MAX_KEY_SIZE: usize = 1000;
pub const MAX_VAL_SIZE: usize = 3000;

pub trait PageManager {
    fn get(&self, id: PageId) -> Result<Arc<Page>>;
    fn alloc(&mut self, page: Page) -> Result<PageId>;
    fn free(&mut self, id: PageId) -> Result<()>;
}

#[derive(Default)]
pub struct BTree {
    pub root: PageId,
}

impl BTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, pages: &impl PageManager, key: &[u8]) -> Result<Option<Vec<u8>>> {
        if self.root == PageId::ZERO {
            return Ok(None);
        }
        let mut id = self.root;
        loop {
            let page = pages.get(id)?;
            let node = NodeRef::parse(page.as_bytes())?;
            let idx = node.search_le(key);
            match node.kind() {
                NodeType::Leaf => {
                    if node.key(idx) == key {
                        return Ok(Some(node.val(idx).to_vec()));
                    }
                    return Ok(None);
                }
                NodeType::Internal => id = PageId(node.ptr(idx)),
            }
        }
    }

    pub fn seek(&self, pages: &impl PageManager, key: &[u8], cmp: Cmp) -> Result<Option<Cursor>> {
        Cursor::seek(pages, self.root, key, cmp)
    }

    pub fn insert(&mut self, pages: &mut impl PageManager, key: &[u8], val: &[u8]) -> Result<()> {
        check_limits(key, val)?;

        if self.root == PageId::ZERO {
            let mut builder = NodeBuilder::new(NodeType::Leaf, 2)?;
            builder.push(0, &[], &[])?;
            builder.push(0, key, val)?;
            self.root = alloc_encoded(pages, builder.finish())?;
            return Ok(());
        }

        let root_page = pages.get(self.root)?;
        let encoded = tree_insert(pages, &root_page, key, val)?;
        let splits = split_node(&encoded)?;
        pages.free(self.root)?;

        if splits.len() == 1 {
            self.root = alloc_encoded(pages, splits.into_iter().next().expect("one split"))?;
            return Ok(());
        }

        let mut root = NodeBuilder::new(NodeType::Internal, splits.len())?;
        for bytes in splits {
            let key0 = NodeRef::parse(&bytes)?.key(0).to_vec();
            let id = alloc_encoded(pages, bytes)?;
            root.push(id.0, &key0, &[])?;
        }
        self.root = alloc_encoded(pages, root.finish())?;
        Ok(())
    }

    pub fn delete(&mut self, pages: &mut impl PageManager, key: &[u8]) -> Result<bool> {
        if self.root == PageId::ZERO {
            return Ok(false);
        }
        let root_page = pages.get(self.root)?;
        let Some(encoded) = tree_delete(pages, &root_page, key)? else {
            return Ok(false);
        };
        pages.free(self.root)?;
        let node = NodeRef::parse(&encoded)?;
        if node.nkeys() == 0 {
            self.root = PageId::ZERO;
        } else {
            self.root = alloc_encoded(pages, encoded)?;
        }
        Ok(true)
    }

    pub fn height(&self, pages: &impl PageManager) -> Result<usize> {
        let mut height = 0;
        let mut id = self.root;
        while id != PageId::ZERO {
            height += 1;
            let page = pages.get(id)?;
            let node = NodeRef::parse(page.as_bytes())?;
            if node.kind() == NodeType::Leaf {
                break;
            }
            id = PageId(node.ptr(0));
        }
        Ok(height)
    }

    pub fn walk(&self, pages: &impl PageManager) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let mut out = Vec::new();
        if self.root == PageId::ZERO {
            return Ok(out);
        }
        walk_node(pages, self.root, &mut out)?;
        for pair in out.windows(2) {
            if pair[0].0 >= pair[1].0 {
                return Err(Error::Corrupted("keys are not sorted"));
            }
        }
        Ok(out)
    }

    pub fn inspect(&self, pages: &impl PageManager) -> Result<TreeStats> {
        let mut stats = TreeStats::default();
        if self.root == PageId::ZERO {
            return Ok(stats);
        }
        let mut seen = HashSet::new();
        inspect_node(pages, self.root, 0, &mut stats, &mut seen)?;
        if stats.min_leaf_depth != stats.max_leaf_depth {
            return Err(Error::Corrupted("leaves have different depths"));
        }
        stats.height = stats.max_leaf_depth + 1;
        Ok(stats)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmp {
    Ge,
    Gt,
    Lt,
    Le,
}

pub fn cmp_ok(key: &[u8], cmp: Cmp, reference: &[u8]) -> bool {
    match cmp {
        Cmp::Ge => key >= reference,
        Cmp::Gt => key > reference,
        Cmp::Lt => key < reference,
        Cmp::Le => key <= reference,
    }
}

struct Frame {
    page: Arc<Page>,
    idx: usize,
}

/// A B+tree cursor: a path from the root to one leaf position.
///
/// Frames own `Arc<Page>` handles, so moving the cursor can read and allocate
/// pages without invalidating the path.
pub struct Cursor {
    path: Vec<Frame>,
    valid: bool,
}

impl Cursor {
    pub fn seek(
        pages: &impl PageManager,
        root: PageId,
        key: &[u8],
        cmp: Cmp,
    ) -> Result<Option<Self>> {
        if root == PageId::ZERO {
            return Ok(None);
        }
        let mut path = Vec::new();
        let mut id = root;
        loop {
            let page = pages.get(id)?;
            let node = NodeRef::parse(page.as_bytes())?;
            let idx = node.search_le(key);
            let kind = node.kind();
            let child = if kind == NodeType::Internal {
                Some(PageId(node.ptr(idx)))
            } else {
                None
            };
            path.push(Frame { page, idx });
            match child {
                Some(next) => id = next,
                None => break,
            }
        }

        let mut cursor = Self { path, valid: true };
        if !cmp_ok(cursor.key(), cmp, key) {
            match cmp {
                Cmp::Ge | Cmp::Gt => cursor.next(pages)?,
                Cmp::Lt | Cmp::Le => cursor.prev(pages)?,
            }
        }
        // The empty key is the tree's internal sentinel, not user data.
        if cursor.valid && cursor.key().is_empty() {
            if matches!(cmp, Cmp::Ge | Cmp::Gt) {
                cursor.next(pages)?;
            } else {
                cursor.valid = false;
            }
        }
        if cursor.valid {
            Ok(Some(cursor))
        } else {
            Ok(None)
        }
    }

    pub fn valid(&self) -> bool {
        self.valid
    }

    pub fn key(&self) -> &[u8] {
        let frame = self.path.last().expect("valid cursor has a leaf");
        let node = NodeRef::parse(frame.page.as_bytes()).expect("valid page");
        node.key(frame.idx)
    }

    pub fn val(&self) -> &[u8] {
        let frame = self.path.last().expect("valid cursor has a leaf");
        let node = NodeRef::parse(frame.page.as_bytes()).expect("valid page");
        node.val(frame.idx)
    }

    pub fn next(&mut self, pages: &impl PageManager) -> Result<()> {
        self.step(pages, true)?;
        if self.valid && self.key().is_empty() {
            self.step(pages, true)?;
        }
        Ok(())
    }

    pub fn prev(&mut self, pages: &impl PageManager) -> Result<()> {
        self.step(pages, false)?;
        if self.valid && self.key().is_empty() {
            self.valid = false;
        }
        Ok(())
    }

    fn step(&mut self, pages: &impl PageManager, forward: bool) -> Result<()> {
        if !self.valid {
            return Ok(());
        }
        let leaf = self.path.len() - 1;
        let nkeys = NodeRef::parse(self.path[leaf].page.as_bytes())?.nkeys();

        if forward {
            if self.path[leaf].idx + 1 < nkeys {
                self.path[leaf].idx += 1;
                return Ok(());
            }
        } else if self.path[leaf].idx > 0 {
            self.path[leaf].idx -= 1;
            return Ok(());
        }

        for level in (0..leaf).rev() {
            let node = NodeRef::parse(self.path[level].page.as_bytes())?;
            let idx = self.path[level].idx;
            if forward {
                if idx + 1 < node.nkeys() {
                    let child = PageId(node.ptr(idx + 1));
                    self.path.truncate(level + 1);
                    self.path[level].idx = idx + 1;
                    self.descend(pages, child, true)?;
                    return Ok(());
                }
            } else if idx > 0 {
                let child = PageId(node.ptr(idx - 1));
                self.path.truncate(level + 1);
                self.path[level].idx = idx - 1;
                self.descend(pages, child, false)?;
                return Ok(());
            }
        }

        self.valid = false;
        Ok(())
    }

    fn descend(&mut self, pages: &impl PageManager, mut id: PageId, leftmost: bool) -> Result<()> {
        loop {
            let page = pages.get(id)?;
            let node = NodeRef::parse(page.as_bytes())?;
            if node.nkeys() == 0 {
                return Err(Error::Corrupted("cursor reached an empty node"));
            }
            let idx = if leftmost { 0 } else { node.nkeys() - 1 };
            let child = if node.kind() == NodeType::Internal {
                Some(PageId(node.ptr(idx)))
            } else {
                None
            };
            self.path.push(Frame { page, idx });
            match child {
                Some(next) => id = next,
                None => return Ok(()),
            }
        }
    }
}

#[derive(Default, Debug)]
pub struct TreeStats {
    pub pages: usize,
    pub keys: usize,
    pub height: usize,
    pub min_leaf_depth: usize,
    pub max_leaf_depth: usize,
}

fn tree_insert(
    pages: &mut impl PageManager,
    page: &Arc<Page>,
    key: &[u8],
    val: &[u8],
) -> Result<Vec<u8>> {
    let node = NodeRef::parse(page.as_bytes())?;
    let idx = node.search_le(key);
    match node.kind() {
        NodeType::Leaf => {
            if node.key(idx) == key {
                leaf_update(&node, idx, key, val)
            } else {
                leaf_insert(&node, idx + 1, key, val)
            }
        }
        NodeType::Internal => {
            let child_id = PageId(node.ptr(idx));
            let child = pages.get(child_id)?;
            let encoded = tree_insert(pages, &child, key, val)?;
            let splits = split_node(&encoded)?;
            pages.free(child_id)?;
            replace_kid(pages, &node, idx, &splits)
        }
    }
}

fn leaf_insert(old: &NodeRef, pos: usize, key: &[u8], val: &[u8]) -> Result<Vec<u8>> {
    let mut builder = NodeBuilder::new(NodeType::Leaf, old.nkeys() + 1)?;
    builder.push_range(old, 0, pos)?;
    builder.push(0, key, val)?;
    builder.push_range(old, pos, old.nkeys() - pos)?;
    Ok(builder.finish())
}

fn leaf_update(old: &NodeRef, idx: usize, key: &[u8], val: &[u8]) -> Result<Vec<u8>> {
    let mut builder = NodeBuilder::new(NodeType::Leaf, old.nkeys())?;
    builder.push_range(old, 0, idx)?;
    builder.push(0, key, val)?;
    builder.push_range(old, idx + 1, old.nkeys() - idx - 1)?;
    Ok(builder.finish())
}

fn replace_kid(
    pages: &mut impl PageManager,
    old: &NodeRef,
    idx: usize,
    kids: &[Vec<u8>],
) -> Result<Vec<u8>> {
    let nkeys = old.nkeys() + kids.len() - 1;
    let mut builder = NodeBuilder::new(NodeType::Internal, nkeys)?;
    builder.push_range(old, 0, idx)?;
    for bytes in kids {
        let kid = NodeRef::parse(bytes)?;
        let id = alloc_encoded(pages, bytes.clone())?;
        builder.push(id.0, kid.key(0), &[])?;
    }
    builder.push_range(old, idx + 1, old.nkeys() - idx - 1)?;
    Ok(builder.finish())
}

fn tree_delete(
    pages: &mut impl PageManager,
    page: &Arc<Page>,
    key: &[u8],
) -> Result<Option<Vec<u8>>> {
    let node = NodeRef::parse(page.as_bytes())?;
    let idx = node.search_le(key);
    match node.kind() {
        NodeType::Leaf => {
            if node.key(idx) != key {
                return Ok(None);
            }
            if node.nkeys() == 1 {
                return Ok(Some(NodeBuilder::new(NodeType::Leaf, 0)?.finish()));
            }
            let mut builder = NodeBuilder::new(NodeType::Leaf, node.nkeys() - 1)?;
            builder.push_range(&node, 0, idx)?;
            builder.push_range(&node, idx + 1, node.nkeys() - idx - 1)?;
            Ok(Some(builder.finish()))
        }
        NodeType::Internal => {
            let child_id = PageId(node.ptr(idx));
            let child = pages.get(child_id)?;
            let Some(encoded) = tree_delete(pages, &child, key)? else {
                return Ok(None);
            };
            pages.free(child_id)?;
            let updated = NodeRef::parse(&encoded)?;
            let (direction, sibling) = should_merge(pages, &node, idx, &updated)?;

            match direction {
                -1 => {
                    let sibling_page = sibling.expect("left sibling");
                    let sibling = NodeRef::parse(sibling_page.as_bytes())?;
                    let mut merged =
                        NodeBuilder::new(updated.kind(), sibling.nkeys() + updated.nkeys())?;
                    merged.push_range(&sibling, 0, sibling.nkeys())?;
                    merged.push_range(&updated, 0, updated.nkeys())?;
                    let encoded = merged.finish();
                    let key0 = NodeRef::parse(&encoded)?.key(0).to_vec();
                    pages.free(PageId(node.ptr(idx - 1)))?;
                    Ok(Some(replace_two_kids(
                        pages,
                        &node,
                        idx - 1,
                        &key0,
                        encoded,
                    )?))
                }
                1 => {
                    let sibling_page = sibling.expect("right sibling");
                    let sibling = NodeRef::parse(sibling_page.as_bytes())?;
                    let mut merged =
                        NodeBuilder::new(updated.kind(), updated.nkeys() + sibling.nkeys())?;
                    merged.push_range(&updated, 0, updated.nkeys())?;
                    merged.push_range(&sibling, 0, sibling.nkeys())?;
                    let encoded = merged.finish();
                    let key0 = NodeRef::parse(&encoded)?.key(0).to_vec();
                    pages.free(PageId(node.ptr(idx + 1)))?;
                    Ok(Some(replace_two_kids(pages, &node, idx, &key0, encoded)?))
                }
                _ if updated.nkeys() == 0 => {
                    if node.nkeys() != 1 || idx != 0 {
                        return Err(Error::Corrupted("empty node has a sibling"));
                    }
                    Ok(Some(NodeBuilder::new(NodeType::Internal, 0)?.finish()))
                }
                _ => Ok(Some(replace_kid(pages, &node, idx, &[encoded])?)),
            }
        }
    }
}

fn should_merge(
    pages: &impl PageManager,
    node: &NodeRef,
    idx: usize,
    updated: &NodeRef,
) -> Result<(i8, Option<Arc<Page>>)> {
    if updated.nbytes() > PAGE_SIZE / 4 {
        return Ok((0, None));
    }
    if idx > 0 {
        let left_page = pages.get(PageId(node.ptr(idx - 1)))?;
        let left = NodeRef::parse(left_page.as_bytes())?;
        if left.nbytes() + updated.nbytes() - HEADER <= PAGE_SIZE {
            return Ok((-1, Some(left_page)));
        }
    }
    if idx + 1 < node.nkeys() {
        let right_page = pages.get(PageId(node.ptr(idx + 1)))?;
        let right = NodeRef::parse(right_page.as_bytes())?;
        if updated.nbytes() + right.nbytes() - HEADER <= PAGE_SIZE {
            return Ok((1, Some(right_page)));
        }
    }
    Ok((0, None))
}

fn replace_two_kids(
    pages: &mut impl PageManager,
    old: &NodeRef,
    idx: usize,
    key: &[u8],
    child: Vec<u8>,
) -> Result<Vec<u8>> {
    let mut builder = NodeBuilder::new(NodeType::Internal, old.nkeys() - 1)?;
    builder.push_range(old, 0, idx)?;
    let id = alloc_encoded(pages, child)?;
    builder.push(id.0, key, &[])?;
    builder.push_range(old, idx + 2, old.nkeys() - idx - 2)?;
    Ok(builder.finish())
}

fn split_node(encoded: &[u8]) -> Result<Vec<Vec<u8>>> {
    let node = NodeRef::parse(encoded)?;
    split3(&node)
}

fn alloc_encoded(pages: &mut impl PageManager, bytes: Vec<u8>) -> Result<PageId> {
    if bytes.len() > PAGE_SIZE {
        return Err(Error::PageFull {
            needed: bytes.len(),
            page: PAGE_SIZE,
        });
    }
    pages.alloc(Page::from_bytes(&bytes)?)
}

fn walk_node(
    pages: &impl PageManager,
    id: PageId,
    out: &mut Vec<(Vec<u8>, Vec<u8>)>,
) -> Result<()> {
    let page = pages.get(id)?;
    let node = NodeRef::parse(page.as_bytes())?;
    match node.kind() {
        NodeType::Leaf => {
            for i in 0..node.nkeys() {
                // The empty key is the tree's sentinel, not user data.
                if !node.key(i).is_empty() {
                    out.push((node.key(i).to_vec(), node.val(i).to_vec()));
                }
            }
        }
        NodeType::Internal => {
            for i in 0..node.nkeys() {
                walk_node(pages, PageId(node.ptr(i)), out)?;
            }
        }
    }
    Ok(())
}

fn inspect_node(
    pages: &impl PageManager,
    id: PageId,
    depth: usize,
    stats: &mut TreeStats,
    seen: &mut HashSet<PageId>,
) -> Result<()> {
    if !seen.insert(id) {
        return Err(Error::Corrupted("node is reachable twice"));
    }
    let page = pages.get(id)?;
    let node = NodeRef::parse(page.as_bytes())?;
    if node.nbytes() > PAGE_SIZE {
        return Err(Error::Corrupted("node is larger than a page"));
    }
    if node.nkeys() == 0 {
        return Err(Error::Corrupted("non-root node is empty"));
    }
    for i in 1..node.nkeys() {
        if node.key(i - 1) >= node.key(i) {
            return Err(Error::Corrupted("keys are not sorted"));
        }
    }

    stats.pages += 1;
    stats.keys += node.nkeys();
    match node.kind() {
        NodeType::Leaf => {
            if stats.min_leaf_depth == 0 || depth < stats.min_leaf_depth {
                stats.min_leaf_depth = depth;
            }
            if depth > stats.max_leaf_depth {
                stats.max_leaf_depth = depth;
            }
        }
        NodeType::Internal => {
            for i in 0..node.nkeys() {
                let child_id = PageId(node.ptr(i));
                inspect_node(pages, child_id, depth + 1, stats, seen)?;
                let child_page = pages.get(child_id)?;
                let child = NodeRef::parse(child_page.as_bytes())?;
                if child.key(0) != node.key(i) {
                    return Err(Error::Corrupted("parent key does not match child"));
                }
            }
        }
    }
    Ok(())
}

pub fn check_limits(key: &[u8], val: &[u8]) -> Result<()> {
    if key.is_empty() {
        return Err(Error::EmptyKey);
    }
    if key.len() > MAX_KEY_SIZE {
        return Err(Error::KeyTooLarge {
            size: key.len(),
            max: MAX_KEY_SIZE,
        });
    }
    if val.len() > MAX_VAL_SIZE {
        return Err(Error::ValueTooLarge {
            size: val.len(),
            max: MAX_VAL_SIZE,
        });
    }
    Ok(())
}
