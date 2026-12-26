<!-- agent-updated: 2026-12-26T17:46:57Z -->
# Design

## Goal

One description of a table that gives typed Rust code and a schema for every
Arrow library, for all Arrow types of the language and any nesting.

## Decisions

1. **The types are those of `arrow-schema`.** The compiler has no type model of
   its own, so it cannot disagree with Arrow, and its result can be given to any
   Arrow function.
2. **A row is a struct with owned values.** The first version had a builder with
   one parameter for every column, which nobody can read with ten columns and
   which could not express deep nesting. A `Vec` of rows needs no builder.
3. **Conversion works column by column.** Every level of nesting turns one
   column of values into one array and hands the flattened values to the next
   level. The same few rules therefore cover any nesting, and `arrow` checks
   each array.
4. **The generated code needs only `arrow`.** The few functions it shares are
   written into the file. There is no runtime crate whose version must match.
5. **Reading is by name and strict in types.** Other libraries change the names
   and nullability of nested fields, so these do not count. Values are never
   converted.
6. **No panics.** Everything that depends on data returns an `ArrowError`.
7. **Problems are found by the compiler.** Unknown keys, wrong types and types
   without Rust code are errors before any Rust code is compiled.

## Costs

- Reading rows allocates every text and list. Code that needs speed uses
  `OrderColumns`, which copies nothing.
- A batch is built from rows that are already in memory. Long tables are written
  in several batches.
- The version of `arrow` in `write_ipc` and in the library's types is part of
  the API. A new major version of `arrow` needs a new version of the library.
