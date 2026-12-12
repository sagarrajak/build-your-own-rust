pub fn reverse_polish_rotation(token: &[&str]) -> Option<i32> {
    let mut stk: Vec<i32> = Vec::new();
    for &c in token {
        match c {
            "*" => {
                let first = stk.pop()?;
                let second = stk.pop()?;
                stk.push(first * second);
            }
            "+" => {
                let first = stk.pop()?;
                let second = stk.pop()?;
                stk.push(first + second);
            }
            "-" => {
                let first = stk.pop()?;
                let second = stk.pop()?;
                stk.push(second - first);
            }
            "/" => {
                let first = stk.pop()?;
                let second = stk.pop()?;
                let out = second.checked_div(first)?;
                stk.push(out);
            }
            c => {
                stk.push(c.parse().unwrap());
            }
        };
    }
    stk.pop()
}

pub fn eval_rpn_works() {
    assert_eq!(reverse_polish_rotation(&["2", "1", "+", "3", "*"]), Some(9));
    assert_eq!(
        reverse_polish_rotation(&["4", "13", "5", "/", "+"]),
        Some(6)
    );
    assert_eq!(reverse_polish_rotation(&["1", "0", "/"]), None);
    assert_eq!(reverse_polish_rotation(&["1", "+"]), None);
    assert_eq!(reverse_polish_rotation(&[]), None);
}
