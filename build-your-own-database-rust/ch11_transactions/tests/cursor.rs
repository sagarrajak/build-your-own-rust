use ch11_transactions::{BTree, Cmp, MemPager};

fn build_tree() -> (BTree, MemPager) {
    let mut pages = MemPager::new();
    let mut tree = BTree::new();
    for i in 0..200u32 {
        tree.insert(&mut pages, format!("k{i:03}").as_bytes(), &i.to_le_bytes())
            .unwrap();
    }
    (tree, pages)
}

fn collect_forward(tree: &BTree, pages: &MemPager, key: &[u8], cmp: Cmp) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = match tree.seek(pages, key, cmp).unwrap() {
        Some(cursor) => cursor,
        None => return out,
    };
    while cursor.valid() {
        out.push(String::from_utf8(cursor.key().to_vec()).unwrap());
        cursor.next(pages).unwrap();
    }
    out
}

fn collect_backward(tree: &BTree, pages: &MemPager, key: &[u8], cmp: Cmp) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = match tree.seek(pages, key, cmp).unwrap() {
        Some(cursor) => cursor,
        None => return out,
    };
    while cursor.valid() {
        out.push(String::from_utf8(cursor.key().to_vec()).unwrap());
        cursor.prev(pages).unwrap();
    }
    out
}

#[test]
fn seek_operators() {
    let (tree, pages) = build_tree();
    let ge = collect_forward(&tree, &pages, b"k050", Cmp::Ge);
    assert_eq!(ge.first().unwrap(), "k050");
    assert_eq!(ge.len(), 150);

    let gt = collect_forward(&tree, &pages, b"k050", Cmp::Gt);
    assert_eq!(gt.first().unwrap(), "k051");

    let le = collect_backward(&tree, &pages, b"k050", Cmp::Le);
    assert_eq!(le.first().unwrap(), "k050");
    assert_eq!(le.last().unwrap(), "k000");

    let lt = collect_backward(&tree, &pages, b"k050", Cmp::Lt);
    assert_eq!(lt.first().unwrap(), "k049");
}

#[test]
fn seek_before_first_and_after_last() {
    let (tree, pages) = build_tree();
    assert_eq!(
        collect_forward(&tree, &pages, b"a", Cmp::Ge)
            .first()
            .unwrap(),
        "k000"
    );
    assert!(collect_forward(&tree, &pages, b"z", Cmp::Ge).is_empty());
    assert_eq!(
        collect_backward(&tree, &pages, b"z", Cmp::Le)
            .first()
            .unwrap(),
        "k199"
    );
    assert!(collect_backward(&tree, &pages, b"a", Cmp::Le).is_empty());
}

#[test]
fn cursor_crosses_leaf_boundaries_both_ways() {
    let (tree, pages) = build_tree();
    let mut cursor = tree.seek(&pages, b"k000", Cmp::Ge).unwrap().unwrap();
    let mut count = 0;
    while cursor.valid() {
        count += 1;
        cursor.next(&pages).unwrap();
    }
    assert_eq!(count, 200);

    let mut cursor = tree.seek(&pages, b"k199", Cmp::Le).unwrap().unwrap();
    let mut count = 0;
    while cursor.valid() {
        count += 1;
        cursor.prev(&pages).unwrap();
    }
    assert_eq!(count, 200);
}

#[test]
fn cursor_values_match_keys() {
    let (tree, pages) = build_tree();
    let mut cursor = tree.seek(&pages, b"k050", Cmp::Ge).unwrap().unwrap();
    for i in 50..60u32 {
        assert_eq!(cursor.key(), format!("k{i:03}").as_bytes());
        assert_eq!(cursor.val(), &i.to_le_bytes());
        cursor.next(&pages).unwrap();
    }
}
