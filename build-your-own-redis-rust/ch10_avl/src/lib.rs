//! Chapter 10: an AVL tree with parent pointers and subtree sizes.
//!
//! The C version uses intrusive pointers. This version keeps the same tree
//! links as `usize` indices into a caller-owned arena. Every node stores both
//! its height and the size of its subtree; the latter turns the tree into an
//! order-statistic tree, which chapter 11 uses for `ZQUERY` offsets.

pub mod avl;
