# Files: what is left

`std/fs`, `std/path` and their modes are in the [README](../README.md#stdfs). The modes are the
ones of `fopen` in C: `w` is `Replace`, `a` is `Append` and `wx` is `New`.

## Later, if a program needs it

- `r+` of C: read and write the same file, and go to a position of it.
- Write to another file and then rename it, so that nobody sees half of it.
- Watch the changes of a folder, permissions and links.
- A `u8[]` needs 24 bytes of memory for each byte. `std/bytes` can have its own list.
