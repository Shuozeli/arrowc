<!-- agent-updated: 2026-12-26T17:46:57Z -->
# arrowc-rs-compiler

Compiles [Apache Arrow](https://arrow.apache.org) schemas written in YAML into
Rust code and Arrow IPC schemas. This is the library behind the command
`arrowc` of the crate `arrowc-rs`.

```rust
let schemas = arrowc_rs_compiler::parse(b"
version: 1
schemas:
  - name: shop.Order
    fields:
      - { name: id, type: int64, nullable: false }
")?;
let code: String = arrowc_rs_compiler::generate_rust(&schemas)?;
let stream: Vec<u8> = arrowc_rs_compiler::write_ipc(&schemas[0].schema)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

- `parse` reads a schema file into `arrow_schema::Schema` values and reports
  all its problems.
- `generate_rust` writes structs that convert from and to record batches.
- `cargo_build::compile` does both in a build script.
- `parse_type` and `format_type` read and write the text of one type, such as
  `map<utf8, list<int32>>`.

The [repository](https://github.com/Shuozeli/arrowc) describes the schema
language and the generated code.
