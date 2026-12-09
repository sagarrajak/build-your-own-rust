//! Chapter 13: an array-encoded minimum heap for TTL deadlines.
//!
//! The book stores the array index inside the `Entry` so the heap can update
//! it while moving items. This version keeps the reverse mapping in a
//! `positions` vector owned by the heap. Same O(log N) operations, no
//! `container_of`, and the heap can be tested on its own.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapItem {
    pub expire_at_ms: u64,
    pub entry_id: usize,
}

#[derive(Default)]
pub struct MinHeap {
    items: Vec<HeapItem>,
    positions: Vec<Option<usize>>,
}

impl MinHeap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn peek(&self) -> Option<HeapItem> {
        self.items.first().copied()
    }

    pub fn expiration_of(&self, entry_id: usize) -> Option<u64> {
        let pos = self.positions.get(entry_id).copied().flatten()?;
        Some(self.items[pos].expire_at_ms)
    }

    /// Add or update the deadline for an entry.
    pub fn upsert(&mut self, entry_id: usize, expire_at_ms: u64) {
        if self.positions.len() <= entry_id {
            self.positions.resize(entry_id + 1, None);
        }

        if let Some(pos) = self.positions[entry_id] {
            self.items[pos].expire_at_ms = expire_at_ms;
            self.update(pos);
            return;
        }

        let pos = self.items.len();
        self.items.push(HeapItem {
            expire_at_ms,
            entry_id,
        });
        self.positions[entry_id] = Some(pos);
        self.update(pos);
    }

    /// Remove an entry's deadline. Returns false if it had none.
    pub fn remove(&mut self, entry_id: usize) -> bool {
        let Some(pos) = self.positions.get(entry_id).copied().flatten() else {
            return false;
        };
        self.remove_at(pos);
        true
    }

    /// Remove and return the earliest deadline.
    pub fn pop(&mut self) -> Option<HeapItem> {
        if self.items.is_empty() {
            return None;
        }
        Some(self.remove_at(0))
    }

    fn remove_at(&mut self, pos: usize) -> HeapItem {
        let last = self.items.len() - 1;
        self.items.swap(pos, last);

        let moved = self.items[pos];
        self.positions[moved.entry_id] = Some(pos);

        let removed = self.items.pop().expect("heap is not empty");
        self.positions[removed.entry_id] = None;

        if pos < self.items.len() {
            self.update(pos);
        }
        removed
    }

    fn update(&mut self, pos: usize) {
        if pos > 0 && self.items[heap_parent(pos)].expire_at_ms > self.items[pos].expire_at_ms {
            self.heap_up(pos);
        } else {
            self.heap_down(pos);
        }
    }

    fn heap_up(&mut self, mut pos: usize) {
        let item = self.items[pos];
        while pos > 0 {
            let parent = heap_parent(pos);
            if self.items[parent].expire_at_ms <= item.expire_at_ms {
                break;
            }
            self.items[pos] = self.items[parent];
            self.positions[self.items[pos].entry_id] = Some(pos);
            pos = parent;
        }
        self.items[pos] = item;
        self.positions[item.entry_id] = Some(pos);
    }

    fn heap_down(&mut self, mut pos: usize) {
        let item = self.items[pos];
        let len = self.items.len();

        loop {
            let left = heap_left(pos);
            let right = heap_right(pos);
            let mut smallest = pos;
            let mut smallest_value = item.expire_at_ms;

            if left < len && self.items[left].expire_at_ms < smallest_value {
                smallest = left;
                smallest_value = self.items[left].expire_at_ms;
            }
            if right < len && self.items[right].expire_at_ms < smallest_value {
                smallest = right;
            }
            if smallest == pos {
                break;
            }

            self.items[pos] = self.items[smallest];
            self.positions[self.items[pos].entry_id] = Some(pos);
            pos = smallest;
        }

        self.items[pos] = item;
        self.positions[item.entry_id] = Some(pos);
    }
}

fn heap_left(i: usize) -> usize {
    i * 2 + 1
}

fn heap_right(i: usize) -> usize {
    i * 2 + 2
}

fn heap_parent(i: usize) -> usize {
    i.div_ceil(2) - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn pops_in_deadline_order() {
        let mut heap = MinHeap::new();
        for (entry_id, deadline) in [(10, 50), (3, 10), (7, 30), (1, 40), (2, 20)] {
            heap.upsert(entry_id, deadline);
        }
        assert_eq!(heap.len(), 5);

        let mut order = Vec::new();
        while let Some(item) = heap.pop() {
            order.push((item.entry_id, item.expire_at_ms));
        }
        assert_eq!(order, vec![(3, 10), (2, 20), (7, 30), (1, 40), (10, 50)]);
    }

    #[test]
    fn updates_move_items_both_ways() {
        let mut heap = MinHeap::new();
        for entry_id in 0..10 {
            heap.upsert(entry_id, 100 + entry_id as u64);
        }

        heap.upsert(9, 1);
        assert_eq!(heap.peek().unwrap().entry_id, 9);
        assert_eq!(heap.expiration_of(9), Some(1));

        heap.upsert(9, 1000);
        assert_eq!(heap.peek().unwrap().entry_id, 0);
        assert_eq!(heap.expiration_of(9), Some(1000));
    }

    #[test]
    fn removes_from_the_middle() {
        let mut heap = MinHeap::new();
        for entry_id in 0..20 {
            heap.upsert(entry_id, entry_id as u64);
        }

        assert!(heap.remove(7));
        assert!(!heap.remove(7));
        assert_eq!(heap.len(), 19);
        assert_eq!(heap.expiration_of(7), None);
        assert_eq!(heap.peek().unwrap().entry_id, 0);
    }

    #[test]
    fn matches_a_sorted_vector() {
        let mut heap = MinHeap::new();
        let mut reference: HashMap<usize, u64> = HashMap::new();
        let mut rng = 0x0123_4567_89ab_cdefu64;

        for _ in 0..5000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let entry_id = (rng % 100) as usize;
            let deadline = rng % 10_000;

            match rng % 4 {
                0 | 1 => {
                    heap.upsert(entry_id, deadline);
                    reference.insert(entry_id, deadline);
                }
                2 => {
                    assert_eq!(heap.remove(entry_id), reference.remove(&entry_id).is_some());
                }
                _ => {
                    assert_eq!(
                        heap.expiration_of(entry_id),
                        reference.get(&entry_id).copied()
                    );
                }
            }

            if let Some(item) = heap.peek() {
                let expected = reference.values().copied().min().unwrap();
                assert_eq!(item.expire_at_ms, expected);
            } else {
                assert!(reference.is_empty());
            }
        }
    }
}
