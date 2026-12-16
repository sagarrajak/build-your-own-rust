use std::{
    io::ErrorKind::NetworkDown,
    time::{Duration, Instant},
};
mod balance_bracket;
mod bst;
mod char_frequency;
mod dedup;
mod distinct_values;
mod first_unique_char;
mod group_anagram;
mod palidron_check;
mod reverse_polish_roatation;
mod reverse_word;
mod rotate_right;
mod string_example;
mod two_sum; // connect the file

use dedup::remove_dublicate;
use palidron_check::palindrome_works;
use rotate_right::rotate_right;

use crate::{
    dedup::remove_dublicate_speed,
    distinct_values::intersection_works,
    reverse_polish_roatation::{eval_rpn_works, reverse_polish_rotation},
    two_sum::two_sum_works,
};
use string_example::Trie;

fn find_works() {
    let mut t = Trie::default();
    t.insert("cart");
    assert!(t.find("cart"));
    assert!(!t.find("car")); // prefix only
    assert!(!t.find("cow")); // missing
    t.insert("car");
    assert!(t.find("car"));
}

fn main() {
    println!("Hello, world!");
    find_works();
    // number_test();
    // loop_example();
    // loop_example_2();
    let products = [1i64, 2, 3, 4, 5, 6, 7];
    let newProducst = runnin_product(&products);
    println!("{:?}", newProducst);
    new_odd_even_label(&newProducst);

    let first = [3, 1, 3, 2, 1, 4];

    // ref example

    let x = 42;
    let y = &x;

    let z = x + *y;
    let w = x + y;

    println!("{}", z);
    println!("{}", w);

    let out = remove_dublicate(&first);
    println!("Removed dublicate {:?}", out);
    let out2 = remove_dublicate_speed(&first);
    println!("remode dublicate fast {:?}", out2);

    let mut rotate = vec![1, 2, 3, 4, 5, 6, 7, 8];
    rotate_right(&mut rotate, 3);
    println!("{:?} roated array", rotate);

    println!("Testing palidron_check");
    palindrome_works();

    println!("Testing char frequency");
    char_frequency::char_freq_works();

    println!("Reverse word");
    reverse_word::reverse_words_works();
    println!("Revere word all test case pass");

    two_sum_works();
    //
    // println!("Testing group_anagram");
    // group_anagram::group_anagrams_works();

    print!("First unique char test");
    first_unique_char::first_unique_works();

    print!("Intersection works");
    intersection_works();

    print!("Testing balanced bracket");
    balance_bracket::balanced_brackets_work();

    print!("Testing reverese polish operation");
    eval_rpn_works();
}

fn number_test() {
    let a: i32 = 10;
    let b: u16 = 100;

    if a < (b as i32) {
        println!("THis dont work");
    }

    let c: f32 = 0.1;
    let d: f32 = 0.2;

    assert!((c + d - 0.3f32).abs() <= f32::EPSILON);

    let collections = [1, 2, 3, 4, 5, 6];
    //
    // for i in 0..&collections.len() {
    //     println!("{}", collections[i]);
    // }
    //
    for i in &collections {
        println!("{} ", i);
    }
}

fn loop_example() {
    let mut counter = 0i64;
    let time_limit = Duration::new(1, 0);

    let start = Instant::now();

    while Instant::now() - start < time_limit {
        counter += 1;
    }
    println!("Counter is {}", counter);
}

fn is_even(n: i32) -> bool {
    n % 2 == 0
}

fn loop_example_2() {
    let mut out: Vec<bool> = Vec::new();
    let collections = [1, 2, 3, 4, 5, 6];
    for i in collections {
        out.push(is_even(i));
    }
    println!("{:?}", out);
}

fn runnin_product(v: &[i64]) -> Vec<i64> {
    v.iter()
        .scan(1i64, |acc, &x| {
            *acc *= x;
            Some(*acc)
        })
        .collect()
}

fn new_odd_even_label(v: &[i64]) {
    let labels: [&str; 6] = std::array::from_fn(|i| if v[i] % 2 == 0 { "Event" } else { "Odd" });
    println!("{:?} ", labels);
}

// O(n2)
