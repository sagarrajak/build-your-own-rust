use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn repl_pipe_smoke_test() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("byodb-cli-{}-{unique}.db", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_byodb"))
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "create table users (id int64, name bytes, primary key (id), index (name));"
        )
        .unwrap();
        writeln!(stdin, "insert into users values (1, 'ada'), (2, 'bob');").unwrap();
        writeln!(stdin, "select * from users index by name = 'ada';").unwrap();
        writeln!(stdin, ".exit").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stdout.contains("2 row(s) inserted"),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("ada"), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stdout.contains("bob") || stdout.contains("ada"),
        "stdout: {stdout}"
    );
    let _ = std::fs::remove_file(&path);
}
