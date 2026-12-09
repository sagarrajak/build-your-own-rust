use std::sync::Arc;

use ch14_sql::{Database, MemFile, QueryResult, Value, execute};

fn db() -> Database {
    let file = MemFile::new();
    Database::open_backend(Arc::new(file)).unwrap()
}

fn into_rows(result: QueryResult) -> (Vec<String>, Vec<Vec<Value>>) {
    match result {
        QueryResult::Rows { columns, rows } => (columns, rows),
        other => panic!("expected rows, got {other:?}"),
    }
}

#[test]
fn create_insert_select() {
    let mut db = db();
    assert_eq!(
        execute(
            &mut db,
            "create table users (
                id int64,
                name bytes,
                age int64,
                primary key (id),
                index (name),
                index (age)
            );"
        )
        .unwrap(),
        QueryResult::Ok
    );
    assert_eq!(
        execute(
            &mut db,
            "insert into users values (1, 'ada', 36), (2, 'bob', 20), (3, 'cyd', 30);"
        )
        .unwrap(),
        QueryResult::Inserted(3)
    );

    let (columns, rows) = into_rows(execute(&mut db, "select * from users;").unwrap());
    assert_eq!(columns, vec!["id", "name", "age"]);
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        vec![
            Value::Int64(1),
            Value::Bytes(b"ada".to_vec()),
            Value::Int64(36)
        ]
    );

    let (_, rows) = into_rows(
        execute(
            &mut db,
            "select name, age + 1 from users index by name = 'ada';",
        )
        .unwrap(),
    );
    assert_eq!(
        rows,
        vec![vec![Value::Bytes(b"ada".to_vec()), Value::Int64(37)]]
    );

    let (_, rows) = into_rows(execute(&mut db, "select * from users filter age > 20;").unwrap());
    assert_eq!(rows.len(), 2);

    let (_, rows) = into_rows(
        execute(
            &mut db,
            "select * from users index by age > 10 and age < 31;",
        )
        .unwrap(),
    );
    assert_eq!(rows.len(), 2);

    let (_, rows) = into_rows(execute(&mut db, "select * from users limit 1;").unwrap());
    assert_eq!(rows.len(), 1);
    let (_, rows) = into_rows(execute(&mut db, "select * from users limit 1, 1;").unwrap());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], Value::Int64(2));
}

#[test]
fn update_delete_and_modes() {
    let mut db = db();
    execute(
        &mut db,
        "create table users (id int64, name bytes, primary key (id), index (name));",
    )
    .unwrap();
    execute(&mut db, "insert into users values (1, 'ada'), (2, 'bob');").unwrap();
    assert_eq!(
        execute(
            &mut db,
            "update users set name = 'ada-lovelace' filter id = 1;"
        )
        .unwrap(),
        QueryResult::Updated(1)
    );
    let (_, rows) = into_rows(
        execute(
            &mut db,
            "select * from users index by name = 'ada-lovelace';",
        )
        .unwrap(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(
        execute(&mut db, "replace into users values (1, 'ada-2');").unwrap(),
        QueryResult::Inserted(1)
    );
    assert_eq!(
        execute(&mut db, "replace into users values (9, 'missing');").unwrap(),
        QueryResult::Inserted(0)
    );
    assert_eq!(
        execute(&mut db, "upsert into users values (9, 'new');").unwrap(),
        QueryResult::Inserted(1)
    );
    assert_eq!(
        execute(&mut db, "delete from users filter id = 2;").unwrap(),
        QueryResult::Deleted(1)
    );
    let (_, rows) = into_rows(execute(&mut db, "select * from users;").unwrap());
    assert_eq!(rows.len(), 2);
}

#[test]
fn persistence_and_reopen() {
    let file = MemFile::new();
    {
        let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
        execute(
            &mut db,
            "create table t (id int64, value bytes, primary key (id));",
        )
        .unwrap();
        execute(&mut db, "insert into t values (1, 'one');").unwrap();
    }
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    let (_, rows) = into_rows(execute(&mut db, "select * from t;").unwrap());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], Value::Bytes(b"one".to_vec()));
}

#[test]
fn errors_are_reported() {
    let mut db = db();
    assert!(execute(&mut db, "select * from missing;").is_err());
    execute(
        &mut db,
        "create table t (id int64, v int64, primary key (id));",
    )
    .unwrap();
    assert!(execute(&mut db, "insert into t values (1, 2, 3);").is_err());
    execute(&mut db, "insert into t values (1, 2);").unwrap();
    assert!(execute(&mut db, "select nope from t;").is_err());
    assert!(execute(&mut db, "select * from t index by missing = 1;").is_err());
    assert!(execute(&mut db, "select 1 / 0 from t;").is_err());
    assert!(execute(&mut db, "update t set nope = 1;").is_err());
}

#[test]
fn expression_precedence_and_boolean() {
    let mut db = db();
    execute(
        &mut db,
        "create table t (a int64, b int64, primary key (a));",
    )
    .unwrap();
    execute(&mut db, "insert into t values (1, 2), (3, 4);").unwrap();
    let (_, rows) = into_rows(execute(&mut db, "select a + b * 2 from t;").unwrap());
    assert_eq!(rows[0][0], Value::Int64(5));
    let (_, rows) = into_rows(
        execute(
            &mut db,
            "select a from t filter not a = 3 and b = 2 or a = 3;",
        )
        .unwrap(),
    );
    assert_eq!(rows.len(), 2);
}

#[test]
fn star_with_empty_table() {
    let mut db = db();
    execute(
        &mut db,
        "create table t (id int64, v bytes, primary key (id));",
    )
    .unwrap();
    let (columns, rows) = into_rows(execute(&mut db, "select * from t;").unwrap());
    assert_eq!(columns, vec!["id", "v"]);
    assert!(rows.is_empty());
}
