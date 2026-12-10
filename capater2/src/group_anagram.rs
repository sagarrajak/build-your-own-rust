use std::{collections::HashMap, hash::Hash, iter};

pub fn group_anagram(words: &[&str]) -> Vec<Vec<String>> {
    let mut seen: HashMap<String, Vec<String>> = HashMap::new();

    for (a, &b) in words.iter().enumerate() {
        let mut items: Vec<char> = b.chars().collect();

        items.sort_unstable();

        let key: String = items.iter().collect();

        seen.entry(key).or_default().push(b.to_string());
    }

    seen.into_values().collect()
}

pub fn group_anagram_second(words: &[&str]) -> Vec<Vec<String>> {
    let mut seen: HashMap<String, Vec<usize>> = HashMap::new();

    for (a, &b) in words.iter().enumerate() {
        let mut items: Vec<char> = b.chars().collect();

        items.sort_unstable();

        let key: String = items.iter().collect();

        seen.entry(key).or_default().push(a);
    }

    seen.values()
        .map(|idx_array| {
            idx_array
                .iter()
                .map(|&idx| words[idx].to_string())
                .collect()
        })
        .collect()
}

pub fn group_anagrams_works() {
    assert_eq!(
        group_anagram_second(&["eat", "tea", "tan", "ate", "nat", "bat"]),
        vec![
            vec!["eat".to_string(), "tea".to_string(), "ate".to_string()],
            vec!["tan".to_string(), "nat".to_string()],
            vec!["bat".to_string()],
        ]
    );
    assert!(group_anagram_second(&[]).is_empty());
}
