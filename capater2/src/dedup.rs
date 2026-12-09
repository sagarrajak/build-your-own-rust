use std::collections::HashSet;

pub fn remove_dublicate(v: &[i32]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    for &x in v {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

pub fn remove_dublicate_speed(v: &[i32]) -> Vec<i32> {
    let mut mp = HashSet::new();
    v.iter().copied().filter(|x| mp.insert(*x)).collect()
}
