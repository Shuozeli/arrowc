<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Architecture

```text
YAML --language.rs--> NamedSchema (arrow_schema::Schema)
                         |-- ipc.rs ------------> Arrow IPC stream
                         '-- rust/plan.rs ------> Module, Record, Union, Slot
                                '-- emit.rs ----> syn::File --prettyplease--> code
```

| Part | Task |
|---|---|
| `compiler/src/language.rs` | Reads a schema file and collects its problems |
| `compiler/src/type_text.rs` | Reads and writes the text of a type |
| `compiler/src/ipc.rs` | Writes the schema as an IPC stream |
| `compiler/src/rust/plan.rs` | Chooses the Rust types and rejects what has none |
| `compiler/src/rust/names.rs` | Turns names into free Rust identifiers |
| `compiler/src/rust/emit.rs` | Writes the planned types; cannot fail |
| `compiler/src/rust/support.rs` | The shared functions in the generated file |
| `compiler/src/cargo_build.rs` | Compiles files in a build script |
| `cli` | The command `arrowc` |
| `conformance` | Generated code for all types, and its tests; not published |

## Tests

- Unit tests of the language, names and generator are next to the code.
- `cli/tests` runs the command.
- `conformance/build.rs` writes a schema with every type inside of every other.
  `tests/all_types.rs` sends random Arrow data for each through the generated
  rows and compares the batches, also for slices and empty batches.
- `conformance/interop/check.py` lets pyarrow validate and compare the same
  data, runs DuckDB queries, and gives Rust the files that both wrote.

```bash
cargo test --release --workspace
cargo build --release -p arrowc-conformance --example interop
uv run --with pyarrow --with pandas --with duckdb conformance/interop/check.py target/release/examples/interop
```

The conformance crate has hundreds of schemas and takes minutes to compile.
