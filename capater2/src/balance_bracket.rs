pub fn is_balanced(s: &str) -> bool {
    let mut vec: Vec<char> = Vec::new();
    for c in s.chars() {
        match c {
            '(' | '[' | '{' => vec.push(c),
            ')' | ']' | '}' => {
                let poped = match vec.pop() {
                    Some(val) => val,
                    None => return false,
                };
                let mapped = match c {
                    ')' => '(',
                    '}' => '{',
                    ']' => '[',
                    _ => unreachable!(),
                };

                if poped != mapped {
                    return false;
                }
            }
            _ => {}
        }
    }
    vec.is_empty()
}

pub fn balanced_brackets_work() {
    assert!(is_balanced("([]{})"));
    assert!(is_balanced(""));
    assert!(is_balanced("a(b)c"));
    assert!(!is_balanced("([)]"));
    assert!(!is_balanced("("));
    assert!(!is_balanced(")("));
}
