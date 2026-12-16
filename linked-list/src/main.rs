use crate::basic_grid::draw_grid;

mod basic_grid;
mod single_linked_list;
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
}
