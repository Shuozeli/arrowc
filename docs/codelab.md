<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Codelab: From a Schema to a Query

You write a schema, generate code, fill a table in Rust and query it with
DuckDB in Python.

## 1. Write the schema

Create a project with `cargo new shop` and add `schemas/orders.yaml`:

```yaml
version: 1
schemas:
  - name: shop.Order
    fields:
      - { name: id, type: int64, nullable: false }
      - { name: total, type: "decimal128(10, 2)" }
      - { name: status, type: "dictionary<int8, utf8>" }
      - { name: items, type: "list<struct<product: utf8, quantity: int32>>" }
```

Check it:

```bash
arrowc --check schemas/orders.yaml
```

No output means that it is correct. Change `int64` to `int65` and try again:

```text
schemas/orders.yaml: field 'shop.Order.id': unknown type 'int65'
```

## 2. Generate the code

Change it back to `int64`, then:

```bash
arrowc --rust --out src schemas/orders.yaml
```

`src/orders.rs` now has the module `shop` with `Order`, `OrderItems` and their
columns.

## 3. Write rows

```bash
cargo add arrow --no-default-features --features ipc
```

`src/main.rs`:

```rust,ignore
mod orders;

use std::fs::File;

use arrow::ipc::writer::StreamWriter;
use orders::shop::{Order, OrderItems};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let order = |id, total, status: &str, quantity| Order {
        id,
        total: Some(total),
        status: Some(status.to_string()),
        items: Some(vec![Some(OrderItems {
            product: Some("Laptop".to_string()),
            quantity: Some(quantity),
        })]),
    };
    let rows = [
        order(1, 129_999, "paid", 1),
        order(2, 259_998, "open", 2),
        order(3, 129_999, "paid", 1),
    ];
    let batch = Order::to_record_batch(&rows)?;
    let mut writer = StreamWriter::try_new(File::create("orders.arrows")?, &batch.schema())?;
    writer.write(&batch)?;
    writer.finish()?;
    Ok(())
}
```

`total` is the unscaled number: `129_999` with scale 2 is 1299.99.

```bash
cargo run
```

## 4. Query them

`query.py`:

```python
import duckdb
import pyarrow as pa

orders = pa.ipc.open_stream("orders.arrows").read_all()
print(duckdb.sql("""
    SELECT status, sum(total) AS total, sum(items[1].quantity) AS pieces
    FROM orders GROUP BY status ORDER BY status
""").fetchall())
```

```bash
uv run --with pyarrow --with duckdb query.py
```

```text
[('open', Decimal('2599.98'), 2), ('paid', Decimal('2599.98'), 2)]
```
