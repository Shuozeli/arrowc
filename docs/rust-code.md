<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Generated Rust Code

One schema file becomes one Rust file. A schema `shop.eu.Order` becomes the
struct `Order` in the module `shop::eu`. The file needs only the crate
`arrow`, tested with versions 58 and 60.

## What a schema becomes

| Item | Use |
|---|---|
| `struct Order` | A row, with one public field for every column |
| `Order::schema()` | The Arrow schema with its metadata |
| `Order::to_record_batch(&[Order])` | Writes rows |
| `Order::from_record_batch(&RecordBatch)` | Reads rows |
| `struct OrderColumns<'a>` | The columns as typed Arrow arrays, without a copy |
| `struct OrderItems`, `OrderItemsColumns` | The same for the struct in the column `items` |
| `enum OrderPayload` | The union in the column `payload`, with one variant for every member |

## Rust types

| Arrow type | Rust type |
|---|---|
| Null | `()` |
| Integers, floats, Boolean | The same type; `float16` is `half::f16` |
| Dates, times, time stamps, durations | The stored `i32` or `i64` |
| `interval` | `i32`, `IntervalDayTime` or `IntervalMonthDayNano` of `arrow` |
| Decimals | The unscaled `i128` or `i256` of `arrow` |
| Text, bytes | `String`, `Vec<u8>` |
| `fixed_size_binary(16)` | `[u8; 16]` |
| Lists | `Vec<T>` |
| `fixed_size_list<T>(3)` | `Box<[T; 3]>` |
| `map<K, V>` | `Vec<(K, V)>`, which keeps the order and equal keys |
| `dictionary<I, T>` | `T`; equal values are stored once |

A nullable value is an `Option`. The null type has no other value, and a union
has its nulls in its members, so neither is an `Option` itself.

## Names

Column names become snake case and types become camel case. Keywords become raw
identifiers such as `r#type`. If a name is taken, it gets a number: the
columns `userId` and `user_id` become `user_id` and `user_id2`. The
documentation of every field has the name and type of its column.

## Reading

Columns are found by name. A batch may have more columns and another order. A
missing column, another type, or a null in a column that is not nullable is an
error that names the column. These differences do not matter:

- names, nullability and metadata of nested fields
- the name of the time zone, but not whether there is one
- the precision of a decimal, but not its scale
- the ids of union members, and whether a union is dense or sparse

## Writing

`to_record_batch` returns an error if a decimal has too many digits, a
dictionary has more values than its index can count, or a column is larger than
its 32 bit offsets allow.

## What has no Rust code

These are errors of the generator:

- dictionaries whose values contain a map or a union, or a dictionary of nested
  values, because `arrow` cannot compare them
- dictionaries of `null`
- Arrow types that the schema language does not have, if the library gets a
  schema from elsewhere
