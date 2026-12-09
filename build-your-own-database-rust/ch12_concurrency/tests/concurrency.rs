use std::sync::{Arc, Barrier};
use std::thread;

use ch12_concurrency::{ColumnType, Database, MemFile, Record, SharedDb, TableDef, def_cols};

fn users() -> TableDef {
    TableDef::new(
        "users",
        def_cols(&[("id", ColumnType::Int64), ("name", ColumnType::Bytes)]),
        1,
    )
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

fn name_of(db: &Database, id: i64) -> Option<Vec<u8>> {
    let mut rec = key(id);
    if !db.get("users", &mut rec).unwrap() {
        return None;
    }
    Some(rec.get("name").unwrap().as_bytes().unwrap().to_vec())
}

#[test]
fn concurrent_readers_and_writer() {
    let file = MemFile::new();
    let shared = Arc::new(SharedDb::open_backend(Arc::new(file)).unwrap());
    shared
        .write(|db| {
            db.create_table(users())?;
            for i in 0..20 {
                db.insert("users", &row(i, "old"))?;
            }
            Ok(())
        })
        .unwrap();

    let barrier = Arc::new(Barrier::new(5));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let shared = shared.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            for _ in 0..500 {
                for id in 0..20 {
                    let value = shared.read(|db| Ok(name_of(db, id))).unwrap().unwrap();
                    assert!(
                        value == b"old" || value == b"new",
                        "reader observed a partial value: {value:?}"
                    );
                }
            }
        }));
    }

    let writer = {
        let shared = shared.clone();
        let barrier = barrier.clone();
        thread::spawn(move || {
            barrier.wait();
            for round in 0..100 {
                let tag = if round % 2 == 0 { "new" } else { "old" };
                shared
                    .write(|db| {
                        let mut tx = db.begin();
                        for id in 0..20 {
                            tx.update("users", &row(id, tag))?;
                        }
                        tx.commit()
                    })
                    .unwrap();
            }
        })
    };

    writer.join().unwrap();
    for handle in handles {
        handle.join().unwrap();
    }
    let final_name = shared.read(|db| Ok(name_of(db, 0))).unwrap();
    assert!(final_name.is_some());
}

#[test]
fn a_read_closure_is_a_snapshot() {
    let file = MemFile::new();
    let shared = Arc::new(SharedDb::open_backend(Arc::new(file)).unwrap());
    shared
        .write(|db| {
            db.create_table(users())?;
            for i in 0..50 {
                db.insert("users", &row(i, "old"))?;
            }
            Ok(())
        })
        .unwrap();

    let writer = {
        let shared = shared.clone();
        thread::spawn(move || {
            for _ in 0..50 {
                shared
                    .write(|db| {
                        let mut tx = db.begin();
                        for id in 0..50 {
                            tx.update("users", &row(id, "new"))?;
                        }
                        tx.commit()
                    })
                    .unwrap();
            }
        })
    };

    for _ in 0..100 {
        shared
            .read(|db| {
                let first = name_of(db, 0).unwrap();
                let last = name_of(db, 49).unwrap();
                assert_eq!(first, last, "read closure saw two different versions");
                Ok(())
            })
            .unwrap();
    }
    writer.join().unwrap();
}

#[test]
fn abort_inside_write_closure_leaves_no_rows() {
    let file = MemFile::new();
    let shared = Arc::new(SharedDb::open_backend(Arc::new(file)).unwrap());
    shared.write(|db| db.create_table(users())).unwrap();
    shared
        .write(|db| {
            let mut tx = db.begin();
            tx.insert("users", &row(1, "ghost"))?;
            tx.abort();
            Ok(())
        })
        .unwrap();
    let found = shared
        .read(|db| {
            let mut rec = key(1);
            db.get("users", &mut rec)
        })
        .unwrap();
    assert!(!found);
}

#[test]
fn shared_db_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SharedDb>();
}

#[test]
fn versioned_free_list_does_not_reuse_newer_pages() {
    use ch12_concurrency::{FreeList, MemFile, PageId, PageIo};
    use std::sync::Arc;

    let file = MemFile::new();
    let mut io = PageIo::new(Arc::new(file), 1);
    let mut free = FreeList::init(&mut io).unwrap();
    free.push(&mut io, PageId(10), 1).unwrap();
    free.push(&mut io, PageId(11), 1).unwrap();
    free.push(&mut io, PageId(12), 2).unwrap();
    free.set_fence();

    free.min_reader = 1;
    assert_eq!(free.pop(&mut io).unwrap(), Some(PageId(10)));
    assert_eq!(free.pop(&mut io).unwrap(), Some(PageId(11)));
    assert_eq!(free.pop(&mut io).unwrap(), None);

    free.min_reader = 2;
    assert_eq!(free.pop(&mut io).unwrap(), Some(PageId(12)));
    assert_eq!(free.pop(&mut io).unwrap(), None);
}
