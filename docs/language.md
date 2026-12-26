<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Schema Language

A schema file is YAML, or JSON, which is a subset of it.

```yaml
version: 1
schemas:
  - name: shop.Order
    metadata: { owner: sales }
    fields:
      - name: id
        type: int64
        nullable: false
        metadata: { unit: none }
      - name: address
        type:
          struct:
            - { name: city, type: utf8, nullable: false }
            - { name: zip, type: utf8 }
```

- `version` is always 1.
- A schema name has letters, digits and `_`, with `.` between its parts. It is
  unique in its file.
- A column name can be any text that is not empty. It is unique in its schema
  or struct.
- `nullable` is `true` if it is missing.
- `metadata` maps text to text and becomes the metadata of the Arrow schema or
  field.
- Unknown keys are errors, so a typing mistake cannot go unnoticed.

## Types

| Text | Arrow type |
|---|---|
| `null` | Null; the column must be nullable |
| `bool` (`boolean`) | Boolean |
| `int8` ... `int64`, `uint8` ... `uint64` | Integers |
| `float16` (`half`), `float32` (`float`), `float64` (`double`) | Floating point |
| `utf8` (`string`), `large_utf8` (`large_string`) | Text with 32 or 64 bit offsets |
| `binary`, `large_binary` | Bytes with 32 or 64 bit offsets |
| `fixed_size_binary(16)` | Bytes of one length |
| `decimal128(10, 2)`, `decimal256(40, 2)` | Decimals with precision (up to 38 or 76) and scale |
| `date32`, `date64` | Days or milliseconds since 1970 |
| `time32[s]`, `time32[ms]`, `time64[us]`, `time64[ns]` | Time of day |
| `timestamp[us]`, `timestamp[us, UTC]` | Time stamp without or with a time zone; units `s`, `ms`, `us`, `ns` |
| `duration[ms]` | Duration; the same units |
| `interval[year_month]`, `interval[day_time]`, `interval[month_day_nano]` | Calendar interval |
| `list<T>`, `large_list<T>` | List with 32 or 64 bit offsets |
| `fixed_size_list<T>(3)` | List of one length |
| `struct<a: T, b: U>` | Struct |
| `map<K, V>` | Map with unsorted keys; `K` is not `null` |
| `dictionary<int32, T>` | Dictionary with an integer index |
| `union<a: T, b: U>` | Dense union of at most 128 members |

In the text of a type, the items of lists, the values of maps and the members
of structs and unions are nullable; the keys of maps are not. A struct that is
written as a mapping (`struct:`) can say `nullable` and `metadata` for its
members.

A type can be nested 64 levels deep.
