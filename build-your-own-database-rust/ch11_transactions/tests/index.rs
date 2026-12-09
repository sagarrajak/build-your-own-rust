use std::sync::Arc;

use ch11_transactions::{Cmp, ColumnType, Database, MemFile, Record, TableDef, Value, def_cols};

fn users() -> TableDef {
    let mut def = TableDef::new(
        "users",
        def_cols(&[
            ("id", ColumnType::Int64),
            ("name", ColumnType::Bytes),
            ("age", ColumnType::Int64),
        ]),
        1,
    );
    def.indexes = vec![vec!["name".into()], vec!["age".into()]];
    def
}

fn row(id: i64, name: &str, age: i64) -> Record {
    let mut rec = Record::new();
    rec.add_int64("id", id)
        .add_bytes("name", name.as_bytes())
        .add_int64("age", age);
    rec
}

fn by_name(name: &str) -> Record {
    let mut rec = Record::new();
    rec.add_bytes("name", name.as_bytes());
    rec
}

fn by_age(age: i64) -> Record {
    let mut rec = Record::new();
    rec.add_int64("age", age);
    rec
}

#[test]
fn index_point_and_range_scans() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users()).unwrap();
    let names = ["ada", "bob", "cyd", "dee", "eve"];
    for (i, name) in names.iter().enumerate() {
        db.insert("users", &row(i as i64, name, (i * 10) as i64))
            .unwrap();
    }

    let point = db
        .scan(
            "users",
            Some(&by_name("cyd")),
            Cmp::Ge,
            Some(&by_name("cyd")),
            Cmp::Le,
        )
        .unwrap();
    assert_eq!(point.len(), 1);
    assert_eq!(point[0].get("id"), Some(&Value::Int64(2)));

    let range = db
        .scan(
            "users",
            Some(&by_name("bob")),
            Cmp::Ge,
            Some(&by_name("dee")),
            Cmp::Le,
        )
        .unwrap();
    assert_eq!(range.len(), 3);
    assert_eq!(range[0].get("name").unwrap().as_bytes().unwrap(), b"bob");
    assert_eq!(range[2].get("name").unwrap().as_bytes().unwrap(), b"dee");

    let ages = db
        .scan(
            "users",
            Some(&by_age(10)),
            Cmp::Gt,
            Some(&by_age(40)),
            Cmp::Le,
        )
        .unwrap();
    assert_eq!(ages.len(), 3); // 20, 30, 40
}

#[test]
fn index_is_maintained_on_update_and_delete() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users()).unwrap();
    db.insert("users", &row(1, "ada", 36)).unwrap();
    db.insert("users", &row(2, "bob", 20)).unwrap();

    assert_eq!(
        db.scan(
            "users",
            Some(&by_name("ada")),
            Cmp::Ge,
            Some(&by_name("ada")),
            Cmp::Le
        )
        .unwrap()
        .len(),
        1
    );
    db.update("users", &row(1, "ada-lovelace", 37)).unwrap();
    assert!(
        db.scan(
            "users",
            Some(&by_name("ada")),
            Cmp::Ge,
            Some(&by_name("ada")),
            Cmp::Le
        )
        .unwrap()
        .is_empty()
    );
    let updated = db
        .scan(
            "users",
            Some(&by_name("ada-lovelace")),
            Cmp::Ge,
            Some(&by_name("ada-lovelace")),
            Cmp::Le,
        )
        .unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].get("age"), Some(&Value::Int64(37)));

    let mut id = Record::new();
    id.add_int64("id", 2);
    assert!(db.delete("users", &id).unwrap());
    assert!(
        db.scan(
            "users",
            Some(&by_name("bob")),
            Cmp::Ge,
            Some(&by_name("bob")),
            Cmp::Le
        )
        .unwrap()
        .is_empty()
    );
    drop(db);
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    let all = db.scan("users", None, Cmp::Ge, None, Cmp::Le).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(
        all[0].get("name").unwrap().as_bytes().unwrap(),
        b"ada-lovelace"
    );
}

#[test]
fn index_prefix_of_multiple_columns() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    let mut def = TableDef::new(
        "t",
        def_cols(&[
            ("id", ColumnType::Int64),
            ("a", ColumnType::Int64),
            ("b", ColumnType::Int64),
            ("c", ColumnType::Bytes),
        ]),
        1,
    );
    def.indexes = vec![vec!["a".into(), "b".into()]];
    db.create_table(def).unwrap();
    let mut id = 0;
    for a in 0..3 {
        for b in 0..3 {
            let mut rec = Record::new();
            rec.add_int64("id", id)
                .add_int64("a", a)
                .add_int64("b", b)
                .add_bytes("c", format!("{a}-{b}"));
            db.insert("t", &rec).unwrap();
            id += 1;
        }
    }
    let mut start = Record::new();
    start.add_int64("a", 1);
    let mut end = Record::new();
    end.add_int64("a", 1);
    let rows = db
        .scan("t", Some(&start), Cmp::Ge, Some(&end), Cmp::Le)
        .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.get("a") == Some(&Value::Int64(1))));

    let mut b_start = Record::new();
    b_start.add_int64("b", 1);
    assert!(
        db.scan("t", Some(&b_start), Cmp::Ge, Some(&b_start), Cmp::Le)
            .is_err()
    );
}

#[test]
fn covering_index_returns_full_rows() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    let mut def = TableDef::new(
        "t",
        def_cols(&[("id", ColumnType::Int64), ("x", ColumnType::Int64)]),
        1,
    );
    def.indexes = vec![vec!["x".into()]];
    db.create_table(def).unwrap();
    for i in 0..10 {
        let mut rec = Record::new();
        rec.add_int64("id", i).add_int64("x", 100 - i);
        db.insert("t", &rec).unwrap();
    }
    let mut key = Record::new();
    key.add_int64("x", 95);
    let rows = db
        .scan("t", Some(&key), Cmp::Ge, Some(&key), Cmp::Le)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("id"), Some(&Value::Int64(5)));
}
