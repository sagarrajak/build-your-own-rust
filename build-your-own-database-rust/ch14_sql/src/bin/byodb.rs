#![forbid(unsafe_code)]
//! A tiny interactive shell for the database.

use std::io::{self, IsTerminal, Write};

use ch14_sql::Database;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "byodb.db".into());
    let mut db = match Database::open(&path) {
        Ok(db) => db,
        Err(err) => {
            eprintln!("cannot open {path}: {err}");
            std::process::exit(1);
        }
    };

    let stdin = io::stdin();
    let interactive = stdin.is_terminal();
    if interactive {
        println!("byodb — type .exit to quit, .help for help");
    }

    let mut buffer = String::new();
    loop {
        if interactive {
            print!("db> ");
            let _ = io::stdout().flush();
        }
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if buffer.is_empty() {
            match trimmed {
                ".exit" | ".quit" => break,
                ".help" => {
                    println!("Enter one SQL statement ending with `;`.");
                    println!("CREATE TABLE, INSERT/REPLACE/UPSERT, SELECT, UPDATE, DELETE.");
                    println!("SELECT supports INDEX BY, FILTER and LIMIT.");
                    continue;
                }
                _ => {}
            }
        }
        buffer.push_str(&line);
        if !buffer.contains(';') {
            continue;
        }
        match db.execute(&buffer) {
            Ok(result) => println!("{}", result.render()),
            Err(err) => eprintln!("error: {err}"),
        }
        buffer.clear();
    }
}
