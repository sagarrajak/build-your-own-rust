use ch11_transactions::{
    ColumnType, Database, MemFile, Record, TableDef, Value, decode_table_def, decode_values,
    def_cols, encode_table_def, encode_values,
};
use std::sync::Arc;

fn record(pairs: &[(&str, Value)]) -> Record {
    let mut rec = Record::new();
    for (col, val) in pairs {
        rec.push((*col).to_owned(), val.clone());
    }
    rec
}

#[test]
fn int64_encoding_preserves_order() {
    let mut values = [i64::MIN, -100, -1, 0, 1, 2, 100, i64::MAX];
    values.sort();
    let mut encoded: Vec<Vec<u8>> = values
        .iter()
        .map(|v| {
            let mut out = Vec::new();
            encode_values(&mut out, &[Value::Int64(*v)]);
            out
        })
        .collect();
    let sorted = {
        let mut copy = encoded.clone();
        copy.sort();
        copy
    };
    assert_eq!(encoded, sorted);
    for (value, bytes) in values.iter().zip(&mut encoded) {
        let decoded = decode_values(bytes, &[ColumnType::Int64]).unwrap();
        assert_eq!(decoded, vec![Value::Int64(*value)]);
    }
}

#[test]
fn bytes_encoding_preserves_order() {
    let values: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![0, 0],
        vec![0, 1],
        vec![1],
        vec![1, 0],
        vec![2],
        vec![0xfd],
        vec![0xfe],
        vec![0xfe, 0],
        vec![0xfe, 0xff],
        vec![0xff],
        vec![0xff, 0],
        vec![0xff, 0xff],
    ];
    let mut logical = values.clone();
    logical.sort();
    let encoded: Vec<Vec<u8>> = logical
        .iter()
        .map(|v| {
            let mut out = Vec::new();
            encode_values(&mut out, &[Value::Bytes(v.clone())]);
            out
        })
        .collect();
    let sorted = {
        let mut copy = encoded.clone();
        copy.sort();
        copy
    };
    assert_eq!(encoded, sorted);
    for (value, bytes) in logical.iter().zip(&encoded) {
        let decoded = decode_values(bytes, &[ColumnType::Bytes]).unwrap();
        assert_eq!(decoded, vec![Value::Bytes(value.clone())]);
    }
}

#[test]
fn table_def_round_trip() {
    let mut def = TableDef::new(
        "users",
        def_cols(&[
            ("id", ColumnType::Int64),
            ("name", ColumnType::Bytes),
            ("age", ColumnType::Int64),
        ]),
        1,
    );
    def.indexes = vec![vec!["name".into(), "id".into()]];
    def.prefix = 16;
    def.index_prefixes = vec![17];
    let encoded = encode_table_def(&def);
    assert_eq!(decode_table_def(&encoded).unwrap(), def);
}

fn users_table() -> TableDef {
    TableDef::new(
        "users",
        def_cols(&[
            ("id", ColumnType::Int64),
            ("name", ColumnType::Bytes),
            ("age", ColumnType::Int64),
        ]),
        1,
    )
}

#[test]
fn table_crud_and_reopen() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    db.create_table(users_table()).unwrap();

    let rec = record(&[
        ("id", Value::Int64(1)),
        ("name", Value::Bytes(b"ada".to_vec())),
        ("age", Value::Int64(36)),
    ]);
    assert!(db.insert("users", &rec).unwrap());
    assert!(!db.insert("users", &rec).unwrap());
    assert!(
        !db.update(
            "users",
            &record(&[
                ("id", Value::Int64(2)),
                ("name", Value::Bytes(b"bob".to_vec())),
                ("age", Value::Int64(20)),
            ]),
        )
        .unwrap()
    );
    assert!(
        db.upsert(
            "users",
            &record(&[
                ("id", Value::Int64(2)),
                ("name", Value::Bytes(b"bob".to_vec())),
                ("age", Value::Int64(20)),
            ]),
        )
        .unwrap()
    );

    let mut key = record(&[("id", Value::Int64(1))]);
    assert!(db.get("users", &mut key).unwrap());
    assert_eq!(key.cols, vec!["id", "name", "age"]);
    assert_eq!(key.get("name"), Some(&Value::Bytes(b"ada".to_vec())));
    assert_eq!(key.get("age"), Some(&Value::Int64(36)));

    assert!(
        db.update(
            "users",
            &record(&[
                ("id", Value::Int64(1)),
                ("name", Value::Bytes(b"ada lovelace".to_vec())),
                ("age", Value::Int64(37)),
            ]),
        )
        .unwrap()
    );
    key = record(&[("id", Value::Int64(1))]);
    assert!(db.get("users", &mut key).unwrap());
    assert_eq!(
        key.get("name").unwrap().as_bytes().unwrap(),
        b"ada lovelace"
    );

    drop(db);
    let mut db = Database::open_backend(Arc::new(file.clone())).unwrap();
    let mut key = record(&[("id", Value::Int64(1))]);
    assert!(db.get("users", &mut key).unwrap());
    assert_eq!(key.get("age"), Some(&Value::Int64(37)));
    assert!(
        db.delete("users", &record(&[("id", Value::Int64(1))]))
            .unwrap()
    );
    assert!(
        !db.get("users", &mut record(&[("id", Value::Int64(1))]))
            .unwrap()
    );
}

#[test]
fn check_record_reorders_and_validates() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users_table()).unwrap();

    let rec = record(&[
        ("age", Value::Int64(10)),
        ("id", Value::Int64(3)),
        ("name", Value::Bytes(b"x".to_vec())),
    ]);
    assert!(db.insert("users", &rec).unwrap());
    let mut got = record(&[("id", Value::Int64(3))]);
    assert!(db.get("users", &mut got).unwrap());
    assert_eq!(
        got.vals,
        vec![
            Value::Int64(3),
            Value::Bytes(b"x".to_vec()),
            Value::Int64(10)
        ]
    );

    assert!(
        db.insert("users", &record(&[("id", Value::Int64(4))]))
            .is_err()
    );
    assert!(
        db.insert(
            "users",
            &record(&[
                ("id", Value::Int64(4)),
                ("name", Value::Bytes(b"x".to_vec())),
                ("age", Value::Int64(1)),
                ("extra", Value::Int64(2)),
            ])
        )
        .is_err()
    );
    assert!(
        db.insert(
            "users",
            &record(&[
                ("id", Value::Int64(5)),
                ("name", Value::Int64(1)),
                ("age", Value::Int64(1)),
            ])
        )
        .is_err()
    );
}

#[test]
fn duplicate_table_and_prefix_allocation() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    db.create_table(users_table()).unwrap();
    assert!(db.create_table(users_table()).is_err());
    let second = TableDef::new(
        "posts",
        def_cols(&[("id", ColumnType::Int64), ("body", ColumnType::Bytes)]),
        1,
    );
    db.create_table(second).unwrap();
    let posts = db.get_table("posts").unwrap();
    let users = db.get_table("users").unwrap();
    assert_ne!(posts.prefix, users.prefix);
    assert!(posts.prefix > users.prefix);
}

#[test]
fn unknown_table_and_missing_column() {
    let file = MemFile::new();
    let mut db = Database::open_backend(Arc::new(file)).unwrap();
    assert!(db.get_table("nope").is_err());
    db.create_table(users_table()).unwrap();
    let mut rec = Record::new();
    assert!(db.get("users", &mut rec).is_err());
}
