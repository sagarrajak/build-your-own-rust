# 01 — Files vs databases

Original chapter: <https://build-your-own.org/database/01_files.html>

## What this crate adds

Three small experiments that establish the vocabulary for the rest of the book:

- `save_data_v1`: truncate and rewrite a file in place. A crash can leave an
  empty or half-written file.
- `save_data_v2`: write a new temporary file, `fsync` it, `rename` it over the
  target, then `fsync` the containing directory. Readers see the old file or
  the new file, never a blend.
- `AppendLog`: length-prefixed records with a checksum. Replay stops at the
  first torn or corrupt record.

```mermaid
flowchart LR
    A[old target] --> B[write temp]
    B --> C[fsync temp]
    C --> D[rename temp to target]
    D --> E[fsync directory]
    E --> F[new target]
```

## Run and test

```bash
cargo test -p ch01_files
```

## Rust notes

- `OpenOptions::create_new` prevents accidental temporary-file reuse.
- `File::sync_all` is `fsync`.
- A directory can be opened as a `File` on Unix and synced the same way.
- The log reader treats a bad checksum as the end of the valid prefix; this is
  the recovery rule the later chapters need.
