# 14 — Query language execution

Original chapter: <https://build-your-own.org/database/14_execution.html>

## What this crate adds

- `execute(db, sql)`, which parses a statement and runs it in a transaction
  (except read-only `SELECT`).
- Expression evaluation over `Record`s: arithmetic, comparisons, boolean
  operators, unary operators, and column references.
- `INDEX BY`, `FILTER`, and `LIMIT` translation into `Database::scan`.
- `INSERT`, `REPLACE`, `UPSERT`, `UPDATE`, and `DELETE`.
- `QueryResult` and a table renderer.
- The `byodb` REPL.

```mermaid
flowchart TD
    S[SQL text] --> P[parser]
    P --> Q{statement}
    Q -->|select| R[build range from INDEX BY]
    R --> SCAN[scan rows]
    SCAN --> F[apply FILTER]
    F --> L[apply LIMIT]
    L --> E[evaluate SELECT expressions]
    Q -->|insert / update / delete| TX[begin transaction]
    TX --> OP[table operations]
    OP --> C[commit once]
    Q -->|create table| TX
```

## REPL

```bash
cargo run -p ch14_sql --bin byodb -- /tmp/demo.db
```

```text
db> create table users (id int64, name bytes, primary key (id), index (name));
ok
db> insert into users values (1, 'ada'), (2, 'bob');
2 row(s) inserted
db> select * from users index by name = 'ada';
id | name
---+-----
1  | ada
db> .exit
```

When stdin is not a terminal, the REPL omits the prompt, which makes it easy to
pipe a script in.

## Run and test

```bash
cargo test -p ch14_sql
```

The tests cover end-to-end SQL, persistence after reopen, all three insert
modes, index and filter scans, limits, expression precedence, error paths, and
a smoke test that pipes SQL into the `byodb` binary.

## Rust notes

- DML statements use `Database::begin` and commit once, so a multi-row insert
  or a multi-row update is atomic.
- `SELECT` is read-only and does not take a write transaction.
- `INDEX BY` conditions are evaluated as literals, then handed to the scanner
  as a start/end key. A single equality becomes a closed range; one lower and
  one upper bound become an open or closed range.
- `SELECT *` expands to the table's columns. Unknown columns are rejected
  before scanning, even when the table is empty.
