use crate::basic_grid::draw_grid;

mod basic_grid;
mod bst;
mod method_example;
mod single_linked_list;

use bst::Bst;

fn check_basic() {
    let mut bst = Bst::new();
    bst.insert(5);
    bst.insert(3);
    bst.insert(8);

    assert!(bst.find(5));
    assert!(bst.find(3));
    assert!(bst.find(8));
    assert!(!bst.find(100));
}

fn check_duplicates() {
    let mut bst = Bst::new();
    bst.insert(5);
    bst.insert(5);

    let root = bst.root.as_ref().unwrap();
    assert!(root.left.is_none());
    assert!(root.right.is_none());
}

fn check() {
    let mut tree = Bst::new();

    for value in [50, 30, 70, 20, 40, 60, 80, 30] {
        tree.insert(value);
    }

    assert!(tree.find(40));
    assert!(tree.find(80));
    assert!(!tree.find(41));
    assert_eq!(tree.walk_in_order(), vec![20, 30, 40, 50, 60, 70, 80]);
}
fn main() {
    println!("Hello, world!");

    let mut counter = 0;

    let output = loop {
        counter += 1;

        if counter == 10 {
            break counter * 2;
        }
    };

    println!("The result is {}", output);

    let y = {
        let x = 3;
        x + 3
    };

    println!("{} value of y is", y);

    let condition = false;

    let values = if condition { 10 } else { 12 };

    println!("values is {}", values);
    draw_grid();

    let mut rec = method_example::Rectangle {
        width: 300,
        height: 100,
    };

    let output = rec.area();
    println!("{} area is ", output);

    check_basic();
    check_duplicates();
    check();
    println!("all checks passed");
}
