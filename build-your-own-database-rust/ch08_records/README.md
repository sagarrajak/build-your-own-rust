# 08 — Rows and columns

Original chapter: <https://build-your-own.org/database/08_records.html>

## What this crate adds

- `Value` (`Int64` or `Bytes`) and `Record`.
- Order-preserving encodings for keys and row values.
- `TableDef` and its binary serialization.
- `Database`: point `get`, `insert`, `update`, `upsert`, `delete`, and
  `create_table`.
- Reserved `@meta` and `@table` tables, plus table-prefix allocation.

A row is split into a primary-key key and a non-primary-key value:

```text
key   = table prefix (big-endian) | encoded PK columns
value =                            encoded non-PK columns
```

```mermaid
flowchart LR
    R[Record] --> K[PK values]
    R --> V[non-PK values]
    K --> EK[order-preserving key]
    V --> EV[order-preserving value]
    EK --> KV[(B+tree KV)]
    EV --> KV
```

## Run and test

```bash
cargo test -p ch08_records
```

The encoding tests sort values logically and assert the encoded bytes sort the
same way, including negative integers, empty strings, `0x00`, `0x01`, `0xfe`,
and `0xff`.

## Rust notes

- Table definitions are length-prefixed binary data rather than JSON. This
  keeps the workspace dependency-free.
- `check_record` accepts columns in any order and reorders them to the schema,
  but rejects missing, extra, duplicate, or wrongly-typed columns.
- `TableDef::validate` allows covering indexes; chapter 10 appends the primary
  key to every index after validation.
