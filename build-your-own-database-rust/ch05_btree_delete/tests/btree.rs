use std::collections::BTreeMap;

use ch05_btree_delete::{BTree, MemPager, NodeBuilder, NodeRef, NodeType};

fn model_insert(model: &mut BTreeMap<Vec<u8>, Vec<u8>>, key: &[u8], val: &[u8]) {
    model.insert(key.to_vec(), val.to_vec());
}

#[test]
fn node_round_trip() {
    let mut builder = NodeBuilder::new(NodeType::Leaf, 2).unwrap();
    builder.push(0, b"k1", b"hi").unwrap();
    builder.push(0, b"k3", b"hello").unwrap();
    let bytes = builder.finish();
    let node = NodeRef::parse(&bytes).unwrap();

    assert_eq!(node.kind(), NodeType::Leaf);
    assert_eq!(node.nkeys(), 2);
    assert_eq!(node.key(0), b"k1");
    assert_eq!(node.val(0), b"hi");
    assert_eq!(node.key(1), b"k3");
    assert_eq!(node.val(1), b"hello");
    assert_eq!(node.nbytes(), bytes.len());
}

#[test]
fn node_rejects_bad_offsets() {
    let mut builder = NodeBuilder::new(NodeType::Leaf, 1).unwrap();
    builder.push(0, b"a", b"b").unwrap();
    let mut bytes = builder.finish();
    let nkeys = 1usize;
    let offset_pos = 4 + 8 * nkeys;
    bytes[offset_pos] = 0xff;
    bytes[offset_pos + 1] = 0xff;
    assert!(NodeRef::parse(&bytes).is_err());
}

#[test]
fn insert_and_get() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    let mut model = BTreeMap::new();

    for i in 0..500u32 {
        let key = format!("key-{i:04}");
        let val = format!("value-{i}");
        tree.insert(&mut pages, key.as_bytes(), val.as_bytes())
            .unwrap();
        model_insert(&mut model, key.as_bytes(), val.as_bytes());
        assert_eq!(
            tree.get(&pages, key.as_bytes()).unwrap().as_deref(),
            Some(val.as_bytes())
        );
    }

    for i in 0..500u32 {
        let key = format!("key-{i:04}");
        let val = format!("value-{i}");
        assert_eq!(
            tree.get(&pages, key.as_bytes()).unwrap().as_deref(),
            Some(val.as_bytes())
        );
    }
    assert!(tree.get(&pages, b"missing").unwrap().is_none());

    let pairs = tree.walk(&pages).unwrap();
    assert_eq!(pairs.len(), model.len());
    for (got, want) in pairs.iter().zip(model.iter()) {
        assert_eq!(&got.0, want.0);
        assert_eq!(&got.1, want.1);
    }
    tree.inspect(&pages).unwrap();
}

#[test]
fn update_existing_key() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    tree.insert(&mut pages, b"k", b"one").unwrap();
    tree.insert(&mut pages, b"k", b"two").unwrap();
    assert_eq!(
        tree.get(&pages, b"k").unwrap().as_deref(),
        Some(&b"two"[..])
    );
    let stats = tree.inspect(&pages).unwrap();
    assert_eq!(stats.keys, 2); // sentinel + k
}

#[test]
fn empty_key_is_rejected() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    assert!(tree.insert(&mut pages, b"", b"empty").is_err());
    assert!(tree.get(&pages, b"").unwrap().is_none());
}

#[test]
fn split_with_max_sized_values() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    let big = vec![7u8; 3000];

    for i in 0..20u8 {
        let key = vec![i; 1000];
        tree.insert(&mut pages, &key, &big).unwrap();
        assert_eq!(tree.get(&pages, &key).unwrap().as_deref(), Some(&big[..]));
    }
    tree.inspect(&pages).unwrap();
    assert!(tree.height(&pages).unwrap() >= 2);
}

#[test]
fn rejects_oversized_key_and_value() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    assert!(tree.insert(&mut pages, &vec![0; 1001], b"v").is_err());
    assert!(tree.insert(&mut pages, b"k", &vec![0; 3001]).is_err());
}

#[test]
fn insertion_order_does_not_matter() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    let keys: Vec<u32> = (0..2000).map(|i| (i * 7919) % 2000).collect();
    for key in keys {
        tree.insert(&mut pages, &key.to_be_bytes(), &key.to_le_bytes())
            .unwrap();
    }
    tree.inspect(&pages).unwrap();
    let pairs = tree.walk(&pages).unwrap();
    assert_eq!(pairs.len(), 2000);
    for (key, val) in pairs {
        let key_num = u32::from_be_bytes(key.try_into().unwrap());
        let val_num = u32::from_le_bytes(val.try_into().unwrap());
        assert_eq!(key_num, val_num);
    }
}

#[test]
fn every_page_fits() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    for i in 0..3000u32 {
        tree.insert(&mut pages, &i.to_be_bytes(), &[1, 2, 3])
            .unwrap();
    }
    let stats = tree.inspect(&pages).unwrap();
    assert!(stats.pages > 1);
    assert!(stats.height >= 2);
}

#[test]
fn delete_existing_and_missing() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    for i in 0..500u32 {
        tree.insert(&mut pages, &i.to_be_bytes(), &i.to_le_bytes())
            .unwrap();
    }
    for i in (0..500u32).step_by(2) {
        assert!(tree.delete(&mut pages, &i.to_be_bytes()).unwrap());
        assert!(tree.get(&pages, &i.to_be_bytes()).unwrap().is_none());
    }
    for i in (1..500u32).step_by(2) {
        assert_eq!(
            tree.get(&pages, &i.to_be_bytes()).unwrap().as_deref(),
            Some(&i.to_le_bytes()[..])
        );
    }
    assert!(!tree.delete(&mut pages, &9999u32.to_be_bytes()).unwrap());
    tree.inspect(&pages).unwrap();
    assert_eq!(tree.walk(&pages).unwrap().len(), 250);
}

#[test]
fn delete_all_leaves_a_sentinel_only_tree() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    for i in 0..300u32 {
        tree.insert(&mut pages, &i.to_be_bytes(), b"v").unwrap();
    }
    for i in 0..300u32 {
        assert!(tree.delete(&mut pages, &i.to_be_bytes()).unwrap());
    }
    assert!(tree.walk(&pages).unwrap().is_empty());
    for i in 0..300u32 {
        assert!(tree.get(&pages, &i.to_be_bytes()).unwrap().is_none());
    }
    tree.inspect(&pages).unwrap();
}

#[test]
fn delete_matches_model() {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    let mut model = BTreeMap::new();
    let mut seed = 123456789u64;
    for _ in 0..5000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let key = ((seed >> 33) % 1000) as u32;
        if seed & 1 == 0 {
            tree.insert(&mut pages, &key.to_be_bytes(), &seed.to_le_bytes())
                .unwrap();
            model.insert(key.to_be_bytes().to_vec(), seed.to_le_bytes().to_vec());
        } else {
            let deleted = tree.delete(&mut pages, &key.to_be_bytes()).unwrap();
            assert_eq!(
                deleted,
                model.remove(key.to_be_bytes().as_slice()).is_some()
            );
        }
    }
    let pairs = tree.walk(&pages).unwrap();
    assert_eq!(pairs.len(), model.len());
    for (key, val) in pairs {
        assert_eq!(model.get(&key), Some(&val));
    }
    tree.inspect(&pages).unwrap();
}
