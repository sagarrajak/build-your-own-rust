use std::{collections::HashMap, iter};

pub fn two_sum(v: &[i32], target: i32) -> Option<(usize, usize)> {
    let mut seen: HashMap<i32, usize> = HashMap::new();

    for (i, x) in v.iter().enumerate() {
        if let Some(j) = seen.get(&(target - x)) {
            return Some((*j, i));
        }
        seen.insert(*x, i);
    }
    None
}

pub fn two_sum_works() {
    println!("started test two sum");
    assert_eq!(two_sum(&[2, 7, 11, 15], 9), Some((0, 1)));
    assert_eq!(two_sum(&[3, 2, 4], 6), Some((1, 2)));
    assert_eq!(two_sum(&[3, 3], 6), Some((0, 1)));
    assert_eq!(two_sum(&[1, 2], 100), None);
    println!("All test passed ");
}
