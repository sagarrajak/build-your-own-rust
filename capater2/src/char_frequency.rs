use std::collections::HashMap;

pub fn char_frequency(s: &str) -> HashMap<char, usize> {
    let mut map: HashMap<char, usize> = HashMap::default();

    for s in s.chars() {
        let mut val = map.entry(s).or_insert(0);
        *val += 1;
    }

    map
}

pub fn char_freq_works() {
    let freq = char_frequency("hello");
    assert_eq!(freq.len(), 4);
    assert_eq!(freq[&'h'], 1);
    assert_eq!(freq[&'l'], 2);
    assert_eq!(freq.get(&'z'), None);
    assert!(char_frequency("").is_empty());
    println!("All test passed for char char_frequency");
}
