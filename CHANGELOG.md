<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Changelog

## 0.1.0 (not released)

A rewrite. The schema language stays the same, but its reader is stricter:
unknown keys, other versions than 1 and invalid schema names are errors.

- The library is `arrowc-rs-compiler` and the command is in `arrowc-rs`. The
  crates `arrowc-schema`, `arrowc-codegen` and `arrowc` are gone.
- Generated code has a struct for every row with `to_record_batch` and
  `from_record_batch` instead of a builder and a reader. It is not compatible
  with the code of the earlier version.
- All types of the language and any nesting have Rust code. Before, maps,
  unions, dictionaries, large and fixed-size lists and intervals made the
  compiler crash, and most other schemas gave code that did not compile.
- Schema names with dots become modules.
- Metadata is part of the generated schema.
- `arrowc` must be told what to write: `--rust`, `--ipc` or `--check`.
- arrow 60.
