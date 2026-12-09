# Wire protocol

This is the book's teaching protocol, **not** Redis RESP. `redis-cli` cannot
talk to this server.

All integers are little-endian. All lengths are unsigned 32-bit byte counts.
Keys, values, member names, and error messages are arbitrary byte sequences
except that error messages are encoded as UTF-8 by the Rust client.

## Outer frame

Every request and every response is one frame:

```text
+-----------+----------------------+
| len: u32  | payload (len bytes)  |
+-----------+----------------------+
```

- `len` covers only the payload.
- The maximum payload is `MAX_MSG = 32 MiB` in chapters 06-14 (`4 KiB` in
  chapter 04).
- A length larger than the limit is a protocol error; the server closes the
  connection.

```mermaid
flowchart LR
    A[4-byte length] --> B[payload]
    B --> C{payload kind}
    C -->|request| D[argument list]
    C -->|response| E[TLV value]
```

## Request payload (chapters 07-14)

A request is a list of byte strings:

```text
+----------+---------+--------+---------+--------+-----+
| nstr:u32 | len:u32 | bytes  | len:u32 | bytes  | ... |
+----------+---------+--------+---------+--------+-----+
```

- `nstr` is the number of arguments, at most `MAX_ARGS = 1024`.
- Each argument is `len:u32` followed by `len` bytes.
- The parser rejects trailing bytes after the last argument.
- An empty argument is legal (`len = 0`).

Example: `SET foo bar`

```text
03 00 00 00              nstr = 3
03 00 00 00 53 45 54     "SET"
03 00 00 00 66 6f 6f     "foo"
03 00 00 00 62 61 72     "bar"
```

The command name is compared ASCII-case-insensitively. Arguments are not
normalized.

## Response payload: TLV (chapters 09-14)

A response is exactly one Tag-Length-Value value:

| Tag | Name | Encoding |
|-----|------|----------|
| 0 | nil | `00` |
| 1 | error | `01` + `code:u32` + `len:u32` + UTF-8 message |
| 2 | string | `02` + `len:u32` + bytes |
| 3 | integer | `03` + `i64` (8 bytes) |
| 4 | double | `04` + IEEE-754 `f64` bits (8 bytes) |
| 5 | array | `05` + `count:u32` + `count` values |

Arrays can contain any value, including other arrays. The decoder limits
nesting depth to 32 and rejects a count that is larger than the remaining
payload (every element needs at least one tag byte).

Error codes used by the server:

| Code | Meaning |
|------|---------|
| 1 | unknown command / empty command |
| 2 | response too big |
| 3 | bad argument (score, TTL, offset, limit) |
| 4 | wrong type |

Example: `GET missing` → nil

```text
00
```

Example: `GET foo` where `foo = "bar"` → string `"bar"`

```text
02 03 00 00 00 62 61 72
```

Example: `ZQUERY ...` → `[ "a", 1.0, "b", 2.0 ]` (flat array)

```text
05 04 00 00 00
02 01 00 00 00 61
04 00 00 00 00 00 00 f0 3f
02 01 00 00 00 62
04 00 00 00 00 00 00 00 40
```

## Commands

| Command | Response |
|---------|----------|
| `PING` | string `PONG` |
| `GET key` | string, nil, or wrong-type error |
| `SET key value` | nil; clears TTL |
| `DEL key` | integer 1/0 |
| `UNLINK key` | integer 1/0; always queues the destructor |
| `KEYS` | array of strings, arbitrary order |
| `DBSIZE` | integer |
| `EXPIRE key ttl_ms` | integer 1/0; `ttl_ms <= 0` deletes |
| `TTL key` | remaining ms, `-1` no TTL, `-2` missing |
| `PERSIST key` | integer 1/0 |
| `ZADD key score member` | integer 1 if new, 0 if updated |
| `ZSCORE key member` | double or nil |
| `ZREM key member` | integer 1/0 |
| `ZCARD key` | integer |
| `ZRANK key member` | zero-based integer rank or nil |
| `ZQUERY key score name offset limit` | flat array `[member, score, ...]` |

`ZQUERY` semantics:

1. Seek to the first `(score, name)` pair `>=` the query tuple.
2. Apply the signed `offset` (negative goes backwards).
3. Return at most `limit` pairs, in ascending `(score, name)` order.
4. Each pair contributes two array elements: member string, then score double.

## Why not RESP?

RESP would be a useful extension, but it would hide the chapter's point:
designing a message boundary and a serialization format. The book deliberately
uses a simpler length-prefixed protocol so the parser is small enough to read
in one sitting. See the `RESP adapter` exercise in chapter 14's README if you
want to add compatibility later.
