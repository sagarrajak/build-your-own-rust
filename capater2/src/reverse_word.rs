pub fn reverse_word(val: &str) -> String {
    let rev = val.split_whitespace();
    rev.rev().collect::<Vec<_>>().join(" ")
}

pub fn reverse_words_works() {
    assert_eq!(reverse_word("the sky is blue"), "blue is sky the");
    assert_eq!(reverse_word("  hello   world  "), "world hello");
    assert_eq!(reverse_word(""), "");
}
