pub fn rotate_right(v: &mut Vec<i32>, k: usize) {
    let n = v.len();
    if n == 0 {
        return;
    }

    let k = k % n;

    if k == 0 {
        return;
    }
    v.reverse();
    v[..k].reverse();
    v[k..].reverse();
}
