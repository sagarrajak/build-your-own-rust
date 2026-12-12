use std::collections::HashMap;

fn first_unique(s: &str) -> Option<usize> {
    let mut freq: HashMap<char, usize> = HashMap::new();

    for char in s.chars() {
        *freq.entry(char).or_insert(0) += 1;
    }

    s.chars().position(|c| 1 == freq[&c])
}

pub fn first_unique_works() {
    assert_eq!(first_unique("leetcode"), Some(0));
    assert_eq!(first_unique("loveleetcode"), Some(2));
    assert_eq!(first_unique("aabb"), None);
    assert_eq!(first_unique(""), None);
}
