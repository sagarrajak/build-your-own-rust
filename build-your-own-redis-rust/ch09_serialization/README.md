# 09 — Data Serialization

Original chapter: <https://build-your-own.org/redis/09_serialization.html>

## What this crate adds

A typed response format instead of `status + data`:

| Tag | Value |
|-----|-------|
| 0 | nil |
| 1 | error: code + UTF-8 message |
| 2 | string: length + bytes |
| 3 | integer: `i64` |
| 4 | double: `f64` bits |
| 5 | array: count + values |

`GET` now returns a string or nil, `DEL` returns an integer, `KEYS` returns an
array of strings, and errors are first-class values. New commands: `KEYS`,
`DBSIZE`, `PING`.

```mermaid
graph TD
    V[Value] --> N[nil: 1 byte]
    V --> E[error: tag + code + string]
    V --> S[string: tag + len + bytes]
    V --> I[integer: tag + i64]
    V --> D[double: tag + f64 bits]
    V --> A[array: tag + count + values]
    A --> V
```

## Response header

The outer frame length is not known until the value is encoded. This port
encodes the value into a temporary `Vec<u8>` and then writes the four-byte
header. The book reserves header space in the output buffer and patches it;
the temporary buffer is simpler and avoids absolute offsets into a compacting
buffer. The extra copy is a deliberate tradeoff.

## Run

```bash
cargo run -p ch09_serialization --bin ch09_server
cargo run -p ch09_serialization --bin ch09_client -- 127.0.0.1:1234 keys
```

## Tests

```bash
cargo test -p ch09_serialization
```

- every TLV type round-trips;
- nested arrays;
- double bit patterns are preserved;
- truncation, trailing bytes, unknown tags, and huge array counts are rejected;
- `KEYS`/`DBSIZE` over TCP;
- unknown command returns a typed error.

## Rust notes

- `Value` derives `PartialEq`, which makes protocol tests concise. `f64` is
  compared bit-for-bit only in the dedicated double test; ordinary equality is
  fine for the values used by the tests.
- `Value::decode` takes a cursor and rejects trailing bytes. It is used by the
  client and tests, not by the server.
- A response above `MAX_MSG` is replaced with a `response too big` error.
