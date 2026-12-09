use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ch11_transactions::{FileBackend, Kv, MemFile, PAGE_SIZE};

fn mem_db() -> (MemFile, Kv) {
    let file = MemFile::new();
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    (file, kv)
}

#[test]
fn set_get_delete_and_reopen() {
    let file = MemFile::new();
    let mut kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    assert!(kv.get(b"a").unwrap().is_none());
    kv.set(b"a", b"1").unwrap();
    kv.set(b"b", b"2").unwrap();
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"1"[..]));
    assert_eq!(kv.get(b"b").unwrap().as_deref(), Some(&b"2"[..]));
    assert!(kv.delete(b"a").unwrap());
    assert!(!kv.delete(b"a").unwrap());
    assert!(kv.get(b"a").unwrap().is_none());

    drop(kv);
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    assert_eq!(kv.get(b"b").unwrap().as_deref(), Some(&b"2"[..]));
    assert!(kv.get(b"a").unwrap().is_none());
}

#[test]
fn real_file_round_trip() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("byodb-ch06-{}-{unique}", std::process::id()));
    let path = dir.join("test.db");
    {
        let mut kv = Kv::open(&path).unwrap();
        kv.set(b"hello", b"world").unwrap();
        kv.set(b"hello", b"again").unwrap();
    }
    {
        let kv = Kv::open(&path).unwrap();
        assert_eq!(kv.get(b"hello").unwrap().as_deref(), Some(&b"again"[..]));
        assert!(kv.get(b"missing").unwrap().is_none());
    }
    let len = std::fs::metadata(&path).unwrap().len();
    assert_eq!(len % PAGE_SIZE as u64, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn failed_data_write_rolls_back() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"old").unwrap();
    file.fail_next_write();
    assert!(kv.set(b"a", b"new").is_err());
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"old"[..]));
}

#[test]
fn failed_data_sync_rolls_back() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"old").unwrap();
    file.fail_next_sync();
    assert!(kv.set(b"a", b"new").is_err());
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"old"[..]));
}

#[test]
fn failed_meta_write_keeps_in_memory_update_but_crash_loses_it() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"old").unwrap();
    file.fail_write_after_syncs(file.syncs() + 1);
    assert!(kv.set(b"a", b"new").is_err());
    assert!(kv.is_failed());
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"new"[..]));

    file.crash();
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"old"[..]));
}

#[test]
fn failed_meta_sync_loses_uncommitted_update_after_crash() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"old").unwrap();
    file.fail_sync_at(file.sync_attempts() + 2);
    assert!(kv.set(b"a", b"new").is_err());
    assert!(kv.is_failed());
    file.crash();
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"old"[..]));
}

#[test]
fn retry_after_meta_failure_rewrites_meta() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"old").unwrap();
    file.fail_write_after_syncs(file.syncs() + 1);
    assert!(kv.set(b"a", b"new").is_err());
    kv.set(b"b", b"two").unwrap();
    drop(kv);
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    assert_eq!(kv.get(b"a").unwrap().as_deref(), Some(&b"new"[..]));
    assert_eq!(kv.get(b"b").unwrap().as_deref(), Some(&b"two"[..]));
}

#[test]
fn corrupted_meta_is_rejected() {
    let file = MemFile::new();
    file.write_at(0, b"not a database").unwrap();
    let err = match Kv::open_backend(Arc::new(file.clone())) {
        Ok(_) => panic!("expected open to fail"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("meta") || err.to_string().contains("signature"));
}

#[test]
fn delete_missing_does_not_commit() {
    let (file, mut kv) = mem_db();
    kv.set(b"a", b"1").unwrap();
    let writes = file.writes();
    assert!(!kv.delete(b"missing").unwrap());
    assert_eq!(file.writes(), writes);
}

#[test]
fn many_keys_survive_reopen() {
    let file = MemFile::new();
    let mut kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    for i in 0..1000u32 {
        kv.set(&i.to_be_bytes(), &i.to_le_bytes()).unwrap();
    }
    drop(kv);
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    for i in 0..1000u32 {
        assert_eq!(
            kv.get(&i.to_be_bytes()).unwrap().as_deref(),
            Some(&i.to_le_bytes()[..])
        );
    }
}

#[test]
fn pages_are_reused_after_delete() {
    let file = MemFile::new();
    let mut kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    for i in 0..500u32 {
        kv.set(&i.to_be_bytes(), &i.to_le_bytes()).unwrap();
    }
    let after_insert = kv.page_count();
    for i in 0..500u32 {
        assert!(kv.delete(&i.to_be_bytes()).unwrap());
    }
    for i in 1000..1500u32 {
        kv.set(&i.to_be_bytes(), &i.to_le_bytes()).unwrap();
    }
    let after_reuse = kv.page_count();
    assert!(
        after_reuse <= after_insert + 16,
        "expected reuse, before={after_insert}, after={after_reuse}"
    );
    for i in 1000..1500u32 {
        assert_eq!(
            kv.get(&i.to_be_bytes()).unwrap().as_deref(),
            Some(&i.to_le_bytes()[..])
        );
    }
    drop(kv);
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    for i in 1000..1500u32 {
        assert_eq!(
            kv.get(&i.to_be_bytes()).unwrap().as_deref(),
            Some(&i.to_le_bytes()[..])
        );
    }
}

#[test]
fn random_workload_matches_model() {
    use std::collections::BTreeMap;
    let file = MemFile::new();
    let mut kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    let mut model = BTreeMap::new();
    let mut seed = 42u64;
    for _ in 0..4000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let key = ((seed >> 33) % 300) as u32;
        if seed & 1 == 0 {
            let val = seed.to_le_bytes();
            kv.set(&key.to_be_bytes(), &val).unwrap();
            model.insert(key.to_be_bytes().to_vec(), val.to_vec());
        } else {
            let deleted = kv.delete(&key.to_be_bytes()).unwrap();
            assert_eq!(
                deleted,
                model.remove(key.to_be_bytes().as_slice()).is_some()
            );
        }
    }
    for (key, val) in &model {
        assert_eq!(kv.get(key).unwrap().as_deref(), Some(val.as_slice()));
    }
    assert!(kv.get(b"definitely-missing").unwrap().is_none());
    drop(kv);
    let kv = Kv::open_backend(Arc::new(file.clone())).unwrap();
    for (key, val) in &model {
        assert_eq!(kv.get(key).unwrap().as_deref(), Some(val.as_slice()));
    }
}
