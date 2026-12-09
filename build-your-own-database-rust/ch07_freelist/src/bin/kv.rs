#![forbid(unsafe_code)]
//! A tiny command-line client for the chapter 7 KV store.

use std::process::exit;

use ch07_freelist::Kv;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        usage();
    }
    let path = &args[1];
    let command = args[2].as_str();
    let mut db = match Kv::open(path) {
        Ok(db) => db,
        Err(err) => {
            eprintln!("open {path}: {err}");
            exit(1);
        }
    };

    let result = match command {
        "get" if args.len() == 4 => db.get(args[3].as_bytes()).map(|value| match value {
            Some(bytes) => println!("{}", display(&bytes)),
            None => println!("(missing)"),
        }),
        "set" if args.len() == 5 => db
            .set(args[3].as_bytes(), args[4].as_bytes())
            .map(|()| println!("ok")),
        "del" if args.len() == 4 => db
            .delete(args[3].as_bytes())
            .map(|deleted| println!("{deleted}")),
        _ => {
            usage();
        }
    };

    if let Err(err) = result {
        eprintln!("error: {err}");
        exit(1);
    }
}

fn usage() -> ! {
    eprintln!("usage: kv <db> get <key>");
    eprintln!("       kv <db> set <key> <value>");
    eprintln!("       kv <db> del <key>");
    exit(2);
}

fn display(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
    }
}
