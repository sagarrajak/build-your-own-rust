use std::{collections::HashSet, hash::Hash};

fn intersection(a: &[i32], b: &[i32]) -> Vec<i32> {
    let mut first: HashSet<i32> = a.iter().copied().collect();
    let mut seen: HashSet<i32> = HashSet::new();

    b.iter()
        .copied()
        .filter(|x| seen.insert(*x) && first.contains(x))
        .collect::<Vec<_>>()
}

pub fn intersection_works() {
    assert_eq!(intersection(&[1, 2, 2, 1], &[2, 2]), vec![2]);
    assert_eq!(
        intersection(&[4, 9, 5, 10], &[9, 4, 9, 8, 4, 10, 10]),
        vec![9, 4, 10]
    );
    assert!(intersection(&[1, 2], &[3, 4]).is_empty());
}
