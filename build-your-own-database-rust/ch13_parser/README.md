# 13 — Query language parser

Original chapter: <https://build-your-own.org/database/13_parser.html>

## What this crate adds

- `Expr`, a syntax tree for literals, columns, unary operators, binary
  operators, stars, and tuples.
- `Statement`: `CreateTable`, `Select`, `Insert`, `Update`, `Delete`.
- A recursive-descent parser with the book's precedence ladder.
- Case-insensitive keywords and `--` line comments.
- Error positions for malformed input.

```mermaid
flowchart TD
    A[or] --> B[and]
    B --> C[not]
    C --> D[comparison]
    D --> E[add / sub]
    E --> F[mul / div / mod]
    F --> G[unary minus]
    G --> H[atom: number, string, name, tuple, star]
```

The parser is stateless apart from a byte position. It never builds a separate
token vector, which keeps the code close to the book's direct parser.

## Grammar

```text
create table t (
    a int64,
    b bytes,
    primary key (a),
    index (b)
);

select expr [as name], ... from t
    [index by cmp [and cmp]]
    [filter expr]
    [limit [offset,] count];

insert into t (a, b) values (1, 'x'), (2, 'y');
replace into t ...;   -- update-only
upsert into t ...;    -- insert or update

update t set a = expr, ... [index by ...] [filter ...] [limit ...];
delete from t [index by ...] [filter ...] [limit ...];
```

## Run and test

```bash
cargo test -p ch13_parser
```

Tests cover every statement, primary-key reordering in `CREATE TABLE`,
precedence, boolean expressions, tuples, comments, error cases, and 2,000
random byte strings that must never panic.

## Rust notes

- `IndexBy` conditions are parsed with a lower-precedence parser that stops
  before `AND`, so `index by a > 1 and a < 5` becomes two separate comparison
  expressions.
- `TableDef::validate` runs at parse time for `CREATE TABLE`, so malformed
  schemas are rejected before any database call.
- `LIMIT` stores an offset and a **count**; the executor computes the end index.
