use std::io::Write;

use ch01_files::{AppendLog, read_log, save_data_v1, save_data_v2};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("byodb-ch01-{name}-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn overwrite_and_atomic_replace() {
    let dir = temp_dir("save");
    let path = dir.join("data.bin");
    save_data_v1(&path, b"one").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"one");
    save_data_v2(&path, b"two").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn temporary_file_does_not_replace_target() {
    let dir = temp_dir("tmp");
    let path = dir.join("data.bin");
    save_data_v1(&path, b"old").unwrap();
    let mut tmp = std::fs::File::create(dir.join("data.bin.tmp.manual")).unwrap();
    tmp.write_all(b"new-but-not-renamed").unwrap();
    tmp.sync_all().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn append_and_read_log() {
    let dir = temp_dir("log");
    let path = dir.join("log.bin");
    let mut log = AppendLog::open(&path).unwrap();
    log.append(b"set a=1").unwrap();
    log.append(b"set b=2").unwrap();
    log.sync().unwrap();
    assert_eq!(
        read_log(&path).unwrap(),
        vec![b"set a=1".to_vec(), b"set b=2".to_vec()]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn torn_last_record_is_ignored() {
    let dir = temp_dir("torn");
    let path = dir.join("log.bin");
    let mut log = AppendLog::open(&path).unwrap();
    log.append(b"good").unwrap();
    log.sync().unwrap();
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    file.write_all(&[4, 0, 0, 0, 1, 2]).unwrap(); // header + partial payload
    file.sync_all().unwrap();
    assert_eq!(read_log(&path).unwrap(), vec![b"good".to_vec()]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn corrupt_checksum_stops_replay() {
    let dir = temp_dir("checksum");
    let path = dir.join("log.bin");
    let mut log = AppendLog::open(&path).unwrap();
    log.append(b"good").unwrap();
    log.append(b"bad").unwrap();
    log.sync().unwrap();
    let mut data = std::fs::read(&path).unwrap();
    data[8] ^= 0xff;
    std::fs::write(&path, data).unwrap();
    assert!(read_log(&path).unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
