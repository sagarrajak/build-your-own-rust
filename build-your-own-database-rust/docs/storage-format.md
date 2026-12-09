# Storage format

All integers in page structures are little-endian. Encoded table keys are
big-endian so that byte comparison is logical comparison. The page size is
4096 bytes and page 0 is the meta page.

## B+tree node

```text
| type | nkeys | pointers  | offsets   | key-values | unused |
|  2B  |  2B   | nkeys*8B  | nkeys*2B  |    ...     |        |
```

- `type`: 1 = internal, 2 = leaf.
- `pointers`: child page numbers for internal nodes; unused for leaves.
- `offsets[i]`: end of the i-th key/value pair relative to the start of the
  key/value area. The start of pair 0 is offset 0; pair i starts at
  `offsets[i-1]`.
- Each pair: `key_size u16 | value_size u16 | key | value`.
- Keys are sorted. An internal node's key is the first key of the child range.
- The root has an empty sentinel key so a lookup always has a position.

## Meta page

Chapter 6:

```text
| signature 16B | root u64 | page_used u64 |
```

Chapter 7 adds the free-list state:

```text
| signature 16B | root u64 | page_used u64 |
| free_head u64 | free_head_seq u64 |
| free_tail u64 | free_tail_seq u64 |
| version u64 |
```

The signature is chapter-specific (`BuildYourOwnDB06`, `...07`, ...), so a file
is never silently opened by a chapter with a different layout.

## Free-list node

Chapter 7 uses 16-byte items so a page can carry `(page, version)` pairs:

```text
| next u64 | page u64 | version u64 | ... |
```

`head_seq` and `tail_seq` are monotonic counters. The item index is
`seq % FREE_LIST_CAP`, where `FREE_LIST_CAP = (4096 - 8) / 16 = 255`.

- Push at the tail, pop at the head (FIFO).
- `max_seq` prevents pages freed by the current update from being reused by
  the same update.
- `min_reader` prevents a page from being reused while a reader at an older
  version can still reach it.

## Order-preserving record encoding

- `int64`: `(value as u64) ^ (1 << 63)`, big-endian. Flipping the sign bit makes
  negative values sort before positive ones.
- `bytes`: null-terminated with escapes:
  - `0x00` -> `0x01 0x01`
  - `0x01` -> `0x01 0x02`
  - if the first byte is `0xfe` or `0xff`, prefix `0xfe` and emit the byte
    unchanged; this reserves `0xff` as a value larger than every encoded
    string, for upper-bound keys.

Encoding whole rows and comparing the resulting bytes therefore gives the same
order as comparing the logical values column by column.

## Table prefixes

- `1`: `@meta` (`key`, `val`)
- `2`: `@table` (`name`, `def`)
- `16+`: user tables, one contiguous block per table:
  - `prefix`: primary key
  - `prefix + 1 ... prefix + n`: secondary indexes

A table definition is a length-prefixed binary structure, not JSON, so the
workspace needs no serialization dependency. It stores names, column types,
primary-key count, index column lists, and the assigned prefixes.

## Row layout

```text
primary key:  prefix u32 | encoded PK columns
row value:                  encoded non-PK columns

index key:    index prefix u32 | encoded index columns | encoded PK columns
index value:  empty
```

Because the primary key is appended to every index, an index entry identifies
exactly one row and can be used for a point lookup back into the table.
