use std::sync::Arc;

use ch11_transactions::{Cmp, ColumnType, Database, MemFile, Record, TableDef, Value, def_cols};

fn users() -> TableDef {
    TableDef::new(
        "users",
        def_cols(&[("id", ColumnType::Int64), ("name", ColumnType::Bytes)]),
        1,
    )
}

fn key(id: i64) -> Record {
    let mut rec = Record::new();
    rec.add_int64("id", id);
    rec
}

fn row(id: i64, name: &str) -> Record {
    let mut rec = Record::new();
    rec.add_int64("id", id).add_bytes("name", name.as_bytes());
    rec
}

#[test]
fn scan_all_and_ranges() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users()).unwrap();
    for i in 0..100 {
        db.insert("users", &row(i, &format!("u{i}"))).unwrap();
    }

    let all = db.scan("users", None, Cmp::Ge, None, Cmp::Le).unwrap();
    assert_eq!(all.len(), 100);
    assert_eq!(all[0].get("id"), Some(&Value::Int64(0)));
    assert_eq!(all[99].get("id"), Some(&Value::Int64(99)));

    let mid = db
        .scan("users", Some(&key(20)), Cmp::Ge, Some(&key(29)), Cmp::Le)
        .unwrap();
    assert_eq!(mid.len(), 10);
    assert_eq!(mid[0].get("id"), Some(&Value::Int64(20)));
    assert_eq!(mid[9].get("id"), Some(&Value::Int64(29)));

    let open_end = db
        .scan("users", Some(&key(95)), Cmp::Ge, None, Cmp::Le)
        .unwrap();
    assert_eq!(open_end.len(), 5);

    let open_start = db
        .scan("users", None, Cmp::Ge, Some(&key(4)), Cmp::Le)
        .unwrap();
    assert_eq!(open_start.len(), 5);

    let reverse = db
        .scan("users", Some(&key(29)), Cmp::Le, Some(&key(20)), Cmp::Ge)
        .unwrap();
    assert_eq!(reverse.len(), 10);
    assert_eq!(reverse[0].get("id"), Some(&Value::Int64(29)));
    assert_eq!(reverse[9].get("id"), Some(&Value::Int64(20)));
}

#[test]
fn scan_empty_and_missing_ranges() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users()).unwrap();
    assert!(
        db.scan("users", None, Cmp::Ge, None, Cmp::Le)
            .unwrap()
            .is_empty()
    );

    db.insert("users", &row(1, "a")).unwrap();
    let empty = db
        .scan("users", Some(&key(10)), Cmp::Ge, Some(&key(20)), Cmp::Le)
        .unwrap();
    assert!(empty.is_empty());
    let below = db
        .scan("users", Some(&key(-10)), Cmp::Ge, Some(&key(0)), Cmp::Le)
        .unwrap();
    assert!(below.is_empty());
}

#[test]
fn scan_survives_reopen_and_delete() {
    let file = MemFile::new();
    {
        let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
        db.create_table(users()).unwrap();
        for i in 0..500 {
            db.insert("users", &row(i, "x")).unwrap();
        }
    }
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    let all = db.scan("users", None, Cmp::Ge, None, Cmp::Le).unwrap();
    assert_eq!(all.len(), 500);
    for i in (0..500).step_by(2) {
        db.delete("users", &key(i)).unwrap();
    }
    let all = db.scan("users", None, Cmp::Ge, None, Cmp::Le).unwrap();
    assert_eq!(all.len(), 250);
    assert!(
        all.iter()
            .all(|rec| rec.get("id").unwrap().as_int64().unwrap() % 2 == 1)
    );
}

#[test]
fn scan_returns_full_records() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    let def = TableDef::new(
        "t",
        def_cols(&[
            ("a", ColumnType::Int64),
            ("b", ColumnType::Bytes),
            ("c", ColumnType::Int64),
        ]),
        2,
    );
    db.create_table(def).unwrap();
    let mut rec = Record::new();
    rec.add_int64("a", 1)
        .add_bytes("b", b"key".as_slice())
        .add_int64("c", 42);
    db.insert("t", &rec).unwrap();
    let rows = db.scan("t", None, Cmp::Ge, None, Cmp::Le).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("c"), Some(&Value::Int64(42)));
}
