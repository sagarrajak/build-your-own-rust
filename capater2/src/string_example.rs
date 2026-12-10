use std::{collections::HashMap, str};

#[derive(Debug, Default)]
struct Node {
    children: HashMap<char, Node>,
    is_word: bool,
}

impl Node {
    fn new() -> Self {
        Self {
            children: HashMap::default(),
            is_word: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Trie {
    root: Node,
}

impl Trie {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, word: &str) {
        let mut node = &mut self.root;
        for c in word.chars() {
            node = node.children.entry(c).or_default();
        }
        node.is_word = true;
    }

    fn search(&self, word: &str) -> Option<&Node> {
        let mut leaf = &self.root;
        for c in word.chars() {
            match leaf.children.get(&c) {
                Some(child) => leaf = child,
                None => return None,
            }
        }
        Some(leaf)
    }

    pub fn find(&self, word: &str) -> bool {
        match self.search(word) {
            Some(node) => node.is_word,
            None => false,
        }
    }
}
