pub fn is_palindrome(s: &str) -> bool {
    let chars: Vec<char> = s
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(|c| c.to_lowercase())
        .collect();

    let mut front = chars.iter();
    let mut back = chars.iter().rev();

    loop {
        match (front.next(), back.next()) {
            (None, None) => return true,
            (Some(left), Some(right)) if left == right => {}
            _ => return false,
        }
    }
}

pub fn palindrome_works() {
    assert!(is_palindrome("A man, a plan, a canal: Panama"));
    assert!(!is_palindrome("race a car"));
    assert!(is_palindrome(""));
    assert!(is_palindrome(".,"));
    assert!(is_palindrome("No 'x' in Nixon"));
    println!("All test case passed");
}
