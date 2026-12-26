<!-- agent-updated: 2026-12-26T17:46:57Z -->
# arrowc

An [Apache Arrow](https://arrow.apache.org) schema compiler in Rust. You write
your schemas once in YAML; `arrowc` turns them into Rust types that read and
write record batches, and into Arrow IPC schemas for every other language.

```yaml
# orders.yaml
version: 1
schemas:
  - name: shop.Order
    fields:
      - { name: id, type: int64, nullable: false }
      - { name: placed_at, type: "timestamp[us, UTC]" }
      - { name: items, type: "list<struct<product: utf8, quantity: int32>>" }
```

```bash
arrowc --rust --ipc --out generated orders.yaml
```

```rust,ignore
use orders::shop::{Order, OrderColumns, OrderItems};

let rows = vec![Order {
    id: 1,
    placed_at: Some(1_705_314_600_000_000),
    items: Some(vec![Some(OrderItems {
        product: Some("Laptop".to_string()),
        quantity: Some(2),
    })]),
}];

let batch = Order::to_record_batch(&rows)?;             // rows to Arrow
assert_eq!(Order::from_record_batch(&batch)?, rows);    // Arrow to rows

let columns = OrderColumns::try_new(&batch)?;           // the arrays, no copy
let ids: &Int64Array = columns.id;
```

## Crates

| Crate | What it is |
|---|---|
| [`arrowc-rs`](cli) | The command `arrowc` |
| [`arrowc-rs-compiler`](compiler) | The library: parser, Rust generator, IPC writer, build scripts |

The generated code needs only the crate `arrow` (tested with 58 and 60,
without default features). It covers every type of the
[schema language](docs/language.md), nested in any way; the
[few exceptions](docs/rust-code.md#what-has-no-rust-code) are compile errors.

## In a build script

```rust,ignore
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::var("OUT_DIR")?;
    arrowc_rs_compiler::cargo_build::compile(&["schemas/orders.yaml"], out.as_ref())?;
    Ok(())
}

// src/lib.rs
pub mod orders {
    include!(concat!(env!("OUT_DIR"), "/orders.rs"));
}
```

## Documentation

- [Schema language](docs/language.md)
- [Generated Rust code](docs/rust-code.md)
- [Codelab](docs/codelab.md): from a schema to a DuckDB query
- [Design](docs/design.md) and [architecture](docs/architecture.md)
- [Tasks](docs/tasks.md)

## License

[Apache-2.0](LICENSE)
