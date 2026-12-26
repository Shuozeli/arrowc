<!-- agent-updated: 2026-12-26T17:46:57Z -->
# arrowc-rs

The command `arrowc` compiles [Apache Arrow](https://arrow.apache.org) schemas
written in YAML or JSON.

```text
arrowc --rust --out DIR FILE...    a Rust file for every schema file
arrowc --ipc --out DIR FILE...     an Arrow IPC schema for every schema
arrowc --check FILE...             only report problems
```

`--rust` and `--ipc` can be combined. Nothing is written if a file has a
problem; the exit code is then 1. The library is `arrowc-rs-compiler`. The
[repository](https://github.com/Shuozeli/arrowc) describes the schema language
and the generated code.
