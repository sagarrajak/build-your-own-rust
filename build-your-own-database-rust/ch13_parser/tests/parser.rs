use ch13_parser::{BinaryOp, ColumnType, Expr, InsertMode, Statement, UnaryOp, parse, parse_bytes};

#[test]
fn parse_create_table() {
    let stmt = parse(
        "create table users (
            id int64,
            name bytes,
            age int64,
            primary key (id),
            index (name),
            index (age)
        );",
    )
    .unwrap();
    let Statement::CreateTable(def) = stmt else {
        panic!("not a create table");
    };
    assert_eq!(def.name, "users");
    assert_eq!(def.cols, vec!["id", "name", "age"]);
    assert_eq!(
        def.types,
        vec![ColumnType::Int64, ColumnType::Bytes, ColumnType::Int64]
    );
    assert_eq!(def.pkeys, 1);
    assert_eq!(
        def.indexes,
        vec![vec!["name".to_string()], vec!["age".to_string()]]
    );
}

#[test]
fn create_table_reorders_primary_key_first() {
    let stmt = parse("create table t (name bytes, id int64, primary key (id));").unwrap();
    let Statement::CreateTable(def) = stmt else {
        panic!("not a create table");
    };
    assert_eq!(def.cols, vec!["id", "name"]);
    assert_eq!(def.types, vec![ColumnType::Int64, ColumnType::Bytes]);
    assert_eq!(def.pkeys, 1);
}

#[test]
fn parse_select_with_index_filter_limit() {
    let stmt = parse(
        "SELECT name AS n, age + 1 FROM users
         INDEX BY name = 'ada' AND age > 20
         FILTER age < 100
         LIMIT 10, 5;",
    )
    .unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    assert_eq!(select.table, "users");
    assert_eq!(select.output.len(), 2);
    assert_eq!(select.names, vec![Some("n".to_string()), None]);
    assert_eq!(select.scan.index.len(), 2);
    assert!(select.scan.filter.is_some());
    assert_eq!(select.scan.offset, 10);
    assert_eq!(select.scan.limit, Some(5));
}

#[test]
fn parse_insert_modes_and_rows() {
    for (sql, mode) in [
        (
            "insert into t (a,b) values (1,'x'), (2,'y');",
            InsertMode::InsertOnly,
        ),
        (
            "replace into t (a,b) values (1,'x');",
            InsertMode::UpdateOnly,
        ),
        ("upsert into t (a,b) values (1,'x');", InsertMode::Upsert),
    ] {
        let stmt = parse(sql).unwrap();
        let Statement::Insert(insert) = stmt else {
            panic!("not an insert");
        };
        assert_eq!(insert.mode, mode);
        assert_eq!(insert.columns, Some(vec!["a".to_string(), "b".to_string()]));
    }
    let stmt = parse("insert into t values (1, 'x');").unwrap();
    let Statement::Insert(insert) = stmt else {
        panic!("not an insert");
    };
    assert!(insert.columns.is_none());
    assert_eq!(insert.rows.len(), 1);
    assert_eq!(insert.rows[0].len(), 2);
}

#[test]
fn parse_update_and_delete() {
    let stmt = parse("update t set a = a + 1, b = 'x' filter a > 0 limit 3;").unwrap();
    let Statement::Update(update) = stmt else {
        panic!("not an update");
    };
    assert_eq!(update.assignments.len(), 2);
    assert!(update.scan.filter.is_some());
    assert_eq!(update.scan.limit, Some(3));

    let stmt = parse("delete from t index by a = 1;").unwrap();
    let Statement::Delete(delete) = stmt else {
        panic!("not a delete");
    };
    assert_eq!(delete.table, "t");
    assert_eq!(delete.scan.index.len(), 1);
}

#[test]
fn operator_precedence() {
    let stmt = parse("select 1 + 2 * 3 from t;").unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    assert_eq!(
        select.output[0],
        Expr::Binary(
            BinaryOp::Add,
            Box::new(Expr::Int(1)),
            Box::new(Expr::Binary(
                BinaryOp::Mul,
                Box::new(Expr::Int(2)),
                Box::new(Expr::Int(3))
            ))
        )
    );

    let stmt = parse("select -a * b from t;").unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    assert_eq!(
        select.output[0],
        Expr::Binary(
            BinaryOp::Mul,
            Box::new(Expr::Unary(
                UnaryOp::Neg,
                Box::new(Expr::Column("a".into()))
            )),
            Box::new(Expr::Column("b".into()))
        )
    );
}

#[test]
fn boolean_precedence_and_tuples() {
    let stmt = parse("select a from t filter not a = 1 and b = 2 or c = 3;").unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    let Expr::Binary(BinaryOp::Or, left, right) = select.scan.filter.unwrap() else {
        panic!("not an OR");
    };
    assert_eq!(
        *right,
        Expr::Binary(
            BinaryOp::Eq,
            Box::new(Expr::Column("c".into())),
            Box::new(Expr::Int(3))
        )
    );
    assert!(matches!(*left, Expr::Binary(BinaryOp::And, _, _)));

    let stmt = parse("select (a, b) from t;").unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    assert!(matches!(select.output[0], Expr::Tuple(_)));
}

#[test]
fn comments_and_case_insensitivity() {
    let stmt = parse(
        "-- a comment
        SELECT Name FROM Users
        -- another
        FILTER Age >= 18;",
    )
    .unwrap();
    let Statement::Select(select) = stmt else {
        panic!("not a select");
    };
    assert_eq!(select.table, "Users");
}

#[test]
fn parse_errors() {
    assert!(parse("").is_err());
    assert!(parse("select from t").is_err());
    assert!(parse("select a from").is_err());
    assert!(parse("create table t (a int64 primary key (a);").is_err());
    assert!(parse("insert into t values (1,;").is_err());
    assert!(parse("update t set where 1;").is_err());
    assert!(parse("select a from t index by a;").is_err());
    assert!(parse("nonsense").is_err());
    assert!(parse("select a from t extra").is_err());
}

#[test]
fn arbitrary_bytes_do_not_panic() {
    let mut seed = 0x1234_5678_9abc_def0u64;
    for _ in 0..2000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let len = (seed % 40) as usize;
        let mut input = Vec::with_capacity(len);
        for _ in 0..len {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            input.push((seed >> 33) as u8);
        }
        let _ = parse_bytes(&input);
    }
}
