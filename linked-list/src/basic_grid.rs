const COLS: usize = 20;
const ROWS: usize = 10;

/// Builds a horizontal border line, e.g. "┌───┬───┬───┐".
fn horizontal_line(left: char, mid: char, right: char) -> String {
    let mut line = String::new();
    line.push(left);
    for col in 0..COLS {
        line.push_str("───");
        line.push(if col == COLS - 1 { right } else { mid });
    }
    line
}

/// Builds a row of empty cells, e.g. "│   │   │   │".
fn cell_row() -> String {
    format!("│{}", "   │".repeat(COLS))
}

pub fn draw_grid() {
    println!("{}", horizontal_line('┌', '┬', '┐'));
    for row in 0..ROWS {
        println!("{}", cell_row());
        if row < ROWS - 1 {
            println!("{}", horizontal_line('├', '┼', '┤'));
        }
    }
    println!("{}", horizontal_line('└', '┴', '┘'));
}
