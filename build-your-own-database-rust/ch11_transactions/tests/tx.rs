use std::sync::Arc;

use ch11_transactions::{ColumnType, Database, MemFile, Record, TableDef, def_cols};

fn users() -> TableDef {
    let mut def = TableDef::new(
        "users",
        def_cols(&[("id", ColumnType::Int64), ("name", ColumnType::Bytes)]),
        1,
    );
    def.indexes = vec![vec!["name".into()]];
    def
}

fn row(id: i64, name: &str) -> Record {
    let mut rec = Record::new();
    rec.add_int64("id", id).add_bytes("name", name.as_bytes());
    rec
}

fn key(id: i64) -> Record {
    let mut rec = Record::new();
    rec.add_int64("id", id);
    rec
}

#[test]
fn commit_and_abort() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users()).unwrap();

    {
        let mut tx = db.begin();
        tx.insert("users", &row(1, "ada")).unwrap();
        tx.insert("users", &row(2, "bob")).unwrap();
        assert!(tx.get("users", &mut key(1)).unwrap());
        tx.commit().unwrap();
    }
    let mut rec = key(1);
    assert!(db.get("users", &mut rec).unwrap());

    {
        let mut tx = db.begin();
        tx.insert("users", &row(3, "cyd")).unwrap();
        assert!(tx.get("users", &mut key(3)).unwrap());
        tx.abort();
    }
    assert!(!db.get("users", &mut key(3)).unwrap());

    drop(db);
    let db = Database::open_backend(Arc::new(file)).unwrap();
    let mut db = db;
    assert!(db.get("users", &mut key(2)).unwrap());
    assert!(!db.get("users", &mut key(3)).unwrap());
}

#[test]
fn create_table_in_transaction() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    {
        let mut tx = db.begin();
        tx.create_table(users()).unwrap();
        tx.insert("users", &row(1, "ada")).unwrap();
        tx.commit().unwrap();
    }
    assert!(db.get_table("users").unwrap().name == "users");

    {
        let mut tx = db.begin();
        let def = TableDef::new(
            "other",
            def_cols(&[("id", ColumnType::Int64), ("x", ColumnType::Bytes)]),
            1,
        );
        tx.create_table(def).unwrap();
        tx.abort();
    }
    assert!(db.get_table("other").is_err());
}

#[test]
fn indexed_update_is_atomic_on_abort() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users()).unwrap();
    db.insert("users", &row(1, "ada")).unwrap();

    {
        let mut tx = db.begin();
        tx.update("users", &row(1, "ada-new")).unwrap();
        let mut name = Record::new();
        name.add_bytes("name", b"ada-new".as_slice());
        let found = tx
            .scan(
                "users",
                Some(&name),
                ch11_transactions::Cmp::Ge,
                Some(&name),
                ch11_transactions::Cmp::Le,
            )
            .unwrap();
        assert_eq!(found.len(), 1);
        tx.abort();
    }

    let mut row = key(1);
    assert!(db.get("users", &mut row).unwrap());
    assert_eq!(row.get("name").unwrap().as_bytes().unwrap(), b"ada");
    let mut name = Record::new();
    name.add_bytes("name", b"ada-new".as_slice());
    assert!(
        db.scan(
            "users",
            Some(&name),
            ch11_transactions::Cmp::Ge,
            Some(&name),
            ch11_transactions::Cmp::Le,
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn drop_without_commit_aborts() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users()).unwrap();
    {
        let mut tx = db.begin();
        tx.insert("users", &row(7, "ghost")).unwrap();
    }
    assert!(!db.get("users", &mut key(7)).unwrap());
}

#[test]
fn commit_failure_rolls_back() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users()).unwrap();
    db.insert("users", &row(1, "old")).unwrap();

    let mut tx = db.begin();
    tx.update("users", &row(1, "new")).unwrap();
    file.fail_next_write();
    assert!(tx.commit().is_err());
    let mut rec = key(1);
    assert!(db.get("users", &mut rec).unwrap());
    assert_eq!(rec.get("name").unwrap().as_bytes().unwrap(), b"old");
}

#[test]
fn multiple_rows_commit_together() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users()).unwrap();
    for i in 0..100 {
        db.insert("users", &row(i, &format!("u{i}"))).unwrap();
    }
    {
        let mut tx = db.begin();
        for i in 0..100 {
            tx.update("users", &row(i, &format!("v{i}"))).unwrap();
        }
        tx.commit().unwrap();
    }
    for i in 0..100 {
        let mut rec = key(i);
        assert!(db.get("users", &mut rec).unwrap());
        assert_eq!(
            rec.get("name").unwrap().as_bytes().unwrap(),
            format!("v{i}").as_bytes()
        );
    }
}
