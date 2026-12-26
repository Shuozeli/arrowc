//! Writes the planned types as Rust code.
//!
//! Values travel column by column. While writing, a column is a
//! `Vec<Option<&T>>` named `values`; [`Emitter::encode`] turns it into an
//! `ArrayRef`. While reading, a column is a reference to its Arrow array named
//! `array`; [`Emitter::decode`] turns it into a `Vec<Option<T>>`. A null
//! parent makes all values below it `None`.
//!
//! The items allow dead code, because a program often only reads or only
//! writes.

use std::collections::{BTreeMap, BTreeSet};

use arrow_schema::{DataType, Field, IntervalUnit, Metadata, TimeUnit};
use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::{format_ident, quote};

use super::plan::{Member, Module, Native, Record, Shape, Slot, Union};
use super::support::{self, Support};
use crate::type_text;

pub fn file(root: &Module) -> syn::File {
    let mut emitter = Emitter {
        depth: 0,
        used: BTreeSet::new(),
    };
    let items = emitter.module(root);
    let support = if emitter.used.is_empty() {
        TokenStream::new()
    } else {
        let name = ident(support::MODULE);
        let code = support::code(&emitter.used);
        quote! { #[allow(dead_code)] mod #name { #code } }
    };
    syn::parse2(quote! { #items #support }).expect("generated code is valid Rust")
}

struct Emitter {
    /// How many modules the current one is below the file.
    depth: usize,
    used: BTreeSet<Support>,
}

fn ident(name: &str) -> Ident {
    Ident::new(name, Span::call_site())
}

/// `value`, which a place that stays in use holds, as a value of its own.
fn duplicate(value: TokenStream, shape: &Shape) -> TokenStream {
    if is_copy(shape) {
        value
    } else {
        quote! { #value.clone() }
    }
}

fn is_copy(shape: &Shape) -> bool {
    match shape {
        Shape::Null | Shape::Boolean | Shape::Primitive { .. } | Shape::FixedBytes { .. } => true,
        Shape::Dictionary { value, .. } => is_copy(&value.shape),
        Shape::Text { .. }
        | Shape::Bytes { .. }
        | Shape::List { .. }
        | Shape::FixedList { .. }
        | Shape::Map { .. }
        | Shape::Struct { .. }
        | Shape::Union { .. } => false,
    }
}

/// The value type of a slot without `Option`.
fn value_type(shape: &Shape) -> TokenStream {
    match shape {
        Shape::Null => quote! { () },
        Shape::Boolean => quote! { bool },
        Shape::Primitive { name, native } => match native {
            Native::Core(native) => {
                let native = ident(native);
                quote! { #native }
            }
            Native::Arrow(native) => {
                let native = ident(native);
                quote! { ::arrow::datatypes::#native }
            }
            Native::Associated => {
                let name = format_ident!("{name}Type");
                quote! { <::arrow::datatypes::#name as ::arrow::datatypes::ArrowPrimitiveType>::Native }
            }
        },
        Shape::Text { .. } => quote! { String },
        Shape::Bytes { .. } => quote! { Vec<u8> },
        Shape::FixedBytes { width } => {
            let width = Literal::usize_unsuffixed(*width);
            quote! { [u8; #width] }
        }
        Shape::List { item, .. } => {
            let item = slot_type(item);
            quote! { Vec<#item> }
        }
        Shape::FixedList { item, size } => {
            let item = slot_type(item);
            let size = Literal::usize_unsuffixed(*size);
            quote! { Box<[#item; #size]> }
        }
        Shape::Map { key, value, .. } => {
            let key = slot_type(key);
            let value = slot_type(value);
            quote! { Vec<(#key, #value)> }
        }
        Shape::Dictionary { value, .. } => value_type(&value.shape),
        Shape::Struct { record, .. } => quote! { #record },
        Shape::Union { name } => quote! { #name },
    }
}

fn slot_type(slot: &Slot) -> TokenStream {
    let value = value_type(&slot.shape);
    if slot.is_optional() {
        quote! { Option<#value> }
    } else {
        value
    }
}

fn array_type(shape: &Shape) -> TokenStream {
    let name = match shape {
        Shape::Null => "NullArray",
        Shape::Boolean => "BooleanArray",
        Shape::Primitive { name, .. } => {
            let name = format_ident!("{name}Array");
            return quote! { ::arrow::array::#name };
        }
        Shape::Text { large: false } => "StringArray",
        Shape::Text { large: true } => "LargeStringArray",
        Shape::Bytes { large: false } => "BinaryArray",
        Shape::Bytes { large: true } => "LargeBinaryArray",
        Shape::FixedBytes { .. } => "FixedSizeBinaryArray",
        Shape::List { large: false, .. } => "ListArray",
        Shape::List { large: true, .. } => "LargeListArray",
        Shape::FixedList { .. } => "FixedSizeListArray",
        Shape::Map { .. } => "MapArray",
        Shape::Dictionary { key, .. } => {
            let key = format_ident!("{key}Type");
            return quote! { ::arrow::array::DictionaryArray<::arrow::datatypes::#key> };
        }
        Shape::Struct { .. } => "StructArray",
        Shape::Union { .. } => "UnionArray",
    };
    let name = ident(name);
    quote! { ::arrow::array::#name }
}

fn time_unit(unit: TimeUnit) -> TokenStream {
    let unit = format_ident!("{unit:?}");
    quote! { ::arrow::datatypes::TimeUnit::#unit }
}

fn interval_unit(unit: IntervalUnit) -> TokenStream {
    let unit = format_ident!("{unit:?}");
    quote! { ::arrow::datatypes::IntervalUnit::#unit }
}

/// The expression for the `DataType` of a slot.
fn data_type(slot: &Slot) -> TokenStream {
    let variant = match (&slot.shape, slot.field.data_type()) {
        (Shape::List { large, item }, _) => {
            let item = field(item);
            let variant = ident(if *large { "LargeList" } else { "List" });
            quote! { #variant(::std::sync::Arc::new(#item)) }
        }
        (Shape::FixedList { item, size }, _) => {
            let item = field(item);
            let size = Literal::usize_unsuffixed(*size);
            quote! { FixedSizeList(::std::sync::Arc::new(#item), #size) }
        }
        (
            Shape::Map {
                entries,
                key,
                value,
            },
            _,
        ) => {
            let entries = map_entries(entries, key, value);
            quote! { Map(::std::sync::Arc::new(#entries), false) }
        }
        (Shape::Dictionary { key, value }, _) => {
            let key = ident(key);
            let value = data_type(value);
            quote! { Dictionary(Box::new(::arrow::datatypes::DataType::#key), Box::new(#value)) }
        }
        (Shape::Struct { record, .. }, _) => quote! { Struct(#record::fields()) },
        (Shape::Union { name }, _) => {
            quote! { Union(#name::fields(), ::arrow::datatypes::UnionMode::Dense) }
        }
        (_, DataType::Timestamp(unit, zone)) => {
            let unit = time_unit(*unit);
            let zone = match zone {
                Some(zone) => {
                    let zone = zone.as_ref();
                    quote! { Some(#zone.into()) }
                }
                None => quote! { None },
            };
            quote! { Timestamp(#unit, #zone) }
        }
        (_, DataType::Time32(unit)) => {
            let unit = time_unit(*unit);
            quote! { Time32(#unit) }
        }
        (_, DataType::Time64(unit)) => {
            let unit = time_unit(*unit);
            quote! { Time64(#unit) }
        }
        (_, DataType::Duration(unit)) => {
            let unit = time_unit(*unit);
            quote! { Duration(#unit) }
        }
        (_, DataType::Interval(unit)) => {
            let unit = interval_unit(*unit);
            quote! { Interval(#unit) }
        }
        (_, DataType::Decimal128(precision, scale)) => {
            let precision = Literal::u8_unsuffixed(*precision);
            let scale = Literal::i8_unsuffixed(*scale);
            quote! { Decimal128(#precision, #scale) }
        }
        (_, DataType::Decimal256(precision, scale)) => {
            let precision = Literal::u8_unsuffixed(*precision);
            let scale = Literal::i8_unsuffixed(*scale);
            quote! { Decimal256(#precision, #scale) }
        }
        (_, DataType::FixedSizeBinary(width)) => {
            let width = Literal::i32_unsuffixed(*width);
            quote! { FixedSizeBinary(#width) }
        }
        (_, plain) => {
            let variant = format_ident!("{plain:?}");
            quote! { #variant }
        }
    };
    quote! { ::arrow::datatypes::DataType::#variant }
}

fn field(slot: &Slot) -> TokenStream {
    new_field(&slot.field, data_type(slot))
}

fn new_field(field: &Field, data_type: TokenStream) -> TokenStream {
    let name = field.name();
    let nullable = field.is_nullable();
    let metadata = if field.metadata().is_empty() {
        TokenStream::new()
    } else {
        let metadata = metadata(field.metadata());
        quote! { .with_metadata(#metadata) }
    };
    quote! { ::arrow::datatypes::Field::new(#name, #data_type, #nullable) #metadata }
}

fn metadata(metadata: &Metadata) -> TokenStream {
    let sorted: BTreeMap<_, _> = metadata.iter().collect();
    let entries = sorted
        .into_iter()
        .map(|(key, value)| quote! { (#key.to_string(), #value.to_string()) });
    quote! { ::std::collections::HashMap::from([#(#entries),*]) }
}

fn fields<'a>(slots: impl ExactSizeIterator<Item = &'a Slot>) -> TokenStream {
    if slots.len() == 0 {
        return quote! { ::arrow::datatypes::Fields::empty() };
    }
    let fields = slots.map(field);
    quote! { ::arrow::datatypes::Fields::from_iter([#(#fields),*]) }
}

fn map_entries(entries: &Field, key: &Slot, value: &Slot) -> TokenStream {
    let fields = fields([key, value].into_iter());
    new_field(
        entries,
        quote! { ::arrow::datatypes::DataType::Struct(#fields) },
    )
}

/// The pattern for the types that can be read into a slot. Names, nullability
/// and metadata of nested fields, the name of the time zone and the precision
/// of decimals do not change what a value means.
fn readable(slot: &Slot) -> TokenStream {
    let pattern = match slot.field.data_type() {
        DataType::Timestamp(unit, zone) => {
            let unit = time_unit(*unit);
            let zone = if zone.is_some() {
                quote! { Some(_) }
            } else {
                quote! { None }
            };
            quote! { Timestamp(#unit, #zone) }
        }
        DataType::Decimal128(_, scale) => {
            let scale = Literal::i8_unsuffixed(*scale);
            quote! { Decimal128(_, #scale) }
        }
        DataType::Decimal256(_, scale) => {
            let scale = Literal::i8_unsuffixed(*scale);
            quote! { Decimal256(_, #scale) }
        }
        DataType::FixedSizeList(_, size) => {
            let size = Literal::i32_unsuffixed(*size);
            quote! { FixedSizeList(_, #size) }
        }
        DataType::List(_) => quote! { List(_) },
        DataType::LargeList(_) => quote! { LargeList(_) },
        DataType::Map(..) => quote! { Map(..) },
        DataType::Dictionary(..) => quote! { Dictionary(..) },
        DataType::Struct(_) => quote! { Struct(_) },
        DataType::Union(..) => quote! { Union(..) },
        _ => return data_type(slot),
    };
    quote! { ::arrow::datatypes::DataType::#pattern }
}

/// A function from a stored value to an `Option` of a reference to it.
fn as_option(slot: &Slot) -> TokenStream {
    if slot.is_optional() {
        quote! { Option::as_ref }
    } else {
        quote! { Some }
    }
}

fn offset_type(large: bool) -> TokenStream {
    if large {
        quote! { i64 }
    } else {
        quote! { i32 }
    }
}

fn error() -> TokenStream {
    quote! { ::arrow::error::ArrowError }
}

fn array_ref() -> TokenStream {
    quote! { ::arrow::array::ArrayRef }
}

impl Emitter {
    fn support(&mut self, support: Support) -> TokenStream {
        self.used.insert(support);
        let up = (0..self.depth).map(|_| quote! { super:: });
        let module = ident(support::MODULE);
        let name = ident(support.name());
        if self.depth == 0 {
            quote! { #module::#name }
        } else {
            quote! { #(#up)* #module::#name }
        }
    }

    fn module(&mut self, module: &Module) -> TokenStream {
        let records: Vec<_> = module
            .records
            .iter()
            .map(|item| self.record(item))
            .collect();
        let unions: Vec<_> = module.unions.iter().map(|item| self.union(item)).collect();
        self.depth += 1;
        let children: Vec<_> = module
            .children
            .iter()
            .map(|(name, child)| {
                let items = self.module(child);
                quote! { pub mod #name { #items } }
            })
            .collect();
        self.depth -= 1;
        quote! { #(#records)* #(#unions)* #(#children)* }
    }

    fn record(&mut self, record: &Record) -> TokenStream {
        let Record {
            name,
            path,
            schema_metadata,
            members,
            ..
        } = record;
        let doc = match schema_metadata {
            Some(_) => format!(" A row of the schema `{path}`."),
            None => format!(" A value of the struct column `{path}`."),
        };
        let fields = members.iter().map(|Member { name, slot }| {
            let doc = member_doc(slot);
            let value = slot_type(slot);
            quote! { #[doc = #doc] pub #name: #value }
        });
        let methods = match schema_metadata {
            Some(metadata) => schema_methods(record, metadata),
            None => struct_methods(record),
        };
        let encode = self.encode_columns(members);
        let columns = self.columns(record);
        quote! {
            #[doc = #doc]
            #[allow(dead_code)]
            #[derive(Debug, Clone, PartialEq)]
            pub struct #name { #(#fields,)* }

            #[allow(dead_code)]
            impl #name {
                #methods
                #encode
            }

            #columns
        }
    }

    /// The function that turns rows into one array for every column.
    fn encode_columns(&mut self, members: &[Member]) -> TokenStream {
        let (array_ref, error) = (array_ref(), error());
        let columns: Vec<_> = members
            .iter()
            .map(|Member { name, slot }| {
                let value = if slot.is_optional() {
                    quote! { row.and_then(|row| row.#name.as_ref()) }
                } else {
                    quote! { row.map(|row| &row.#name) }
                };
                let encoded = self.encode(slot);
                quote! {{
                    let values: Vec<_> = rows.iter().map(|row| #value).collect();
                    #encoded
                }}
            })
            .collect();
        let names: Vec<_> = (0..members.len())
            .map(|index| format_ident!("column_{index}"))
            .collect();
        let rows = ident(if members.is_empty() { "_rows" } else { "rows" });
        quote! {
            fn arrays(#rows: &[Option<&Self>]) -> Result<Vec<#array_ref>, #error> {
                #(let #names = #columns;)*
                Ok(vec![#(#names),*])
            }
        }
    }

    /// Statements and a final expression that turn `values` into an
    /// `ArrayRef`.
    fn encode(&mut self, slot: &Slot) -> TokenStream {
        let array_ref = array_ref();
        let array = array_type(&slot.shape);
        match &slot.shape {
            Shape::Null => quote! {
                ::std::sync::Arc::new(#array::new(values.len())) as #array_ref
            },
            Shape::Boolean => quote! {
                ::std::sync::Arc::new(
                    values.iter().map(|value| value.copied()).collect::<#array>()
                ) as #array_ref
            },
            Shape::Primitive { .. } => {
                let parameters = match slot.field.data_type() {
                    DataType::Timestamp(_, Some(zone)) => {
                        let zone = zone.as_ref();
                        quote! { .with_timezone(#zone) }
                    }
                    DataType::Decimal128(precision, scale)
                    | DataType::Decimal256(precision, scale) => {
                        let precision = Literal::u8_unsuffixed(*precision);
                        let scale = Literal::i8_unsuffixed(*scale);
                        return quote! {
                            let array = values.iter().map(|value| value.copied()).collect::<#array>();
                            array.validate_decimal_precision(#precision)?;
                            ::std::sync::Arc::new(
                                array.with_precision_and_scale(#precision, #scale)?
                            ) as #array_ref
                        };
                    }
                    _ => TokenStream::new(),
                };
                quote! {
                    ::std::sync::Arc::new(
                        values.iter().map(|value| value.copied()).collect::<#array>() #parameters
                    ) as #array_ref
                }
            }
            Shape::Text { large } => {
                let text = self.support(Support::Text);
                let offset = offset_type(*large);
                quote! { #text::<#offset>(&values)? }
            }
            Shape::Bytes { large } => {
                let bytes = self.support(Support::Bytes);
                let offset = offset_type(*large);
                quote! { #bytes::<#offset>(&values)? }
            }
            Shape::FixedBytes { width } => {
                let fixed_bytes = self.support(Support::FixedBytes);
                let width = Literal::usize_unsuffixed(*width);
                quote! { #fixed_bytes(#width, &values)? }
            }
            Shape::List { large, item } => {
                let nulls = self.support(Support::Nulls);
                let offsets = self.support(Support::Offsets);
                let offset = offset_type(*large);
                let item_field = field(item);
                let as_option = as_option(item);
                let items = self.encode(item);
                quote! {
                    let nulls = #nulls(&values);
                    let offsets = #offsets::<#offset>(
                        values.iter().map(|value| value.map_or(0, |value| value.len()))
                    )?;
                    let values: Vec<_> =
                        values.into_iter().flatten().flatten().map(#as_option).collect();
                    let items = { #items };
                    ::std::sync::Arc::new(#array::try_new(
                        ::std::sync::Arc::new(#item_field), offsets, items, nulls,
                    )?) as #array_ref
                }
            }
            Shape::FixedList { item, size } => {
                let nulls = self.support(Support::Nulls);
                let size = Literal::usize_unsuffixed(*size);
                let item_field = field(item);
                let as_option = as_option(item);
                let items = self.encode(item);
                quote! {
                    let nulls = #nulls(&values);
                    let mut items = Vec::with_capacity(values.len() * #size);
                    for value in values {
                        match value {
                            Some(value) => items.extend(value.iter().map(#as_option)),
                            None => items.extend([None; #size]),
                        }
                    }
                    let values = items;
                    let items = { #items };
                    ::std::sync::Arc::new(#array::try_new(
                        ::std::sync::Arc::new(#item_field), #size, items, nulls,
                    )?) as #array_ref
                }
            }
            Shape::Map {
                entries,
                key,
                value,
            } => {
                let nulls = self.support(Support::Nulls);
                let offsets = self.support(Support::Offsets);
                let fields = fields([key.as_ref(), value.as_ref()].into_iter());
                let entries = new_field(
                    entries,
                    quote! { ::arrow::datatypes::DataType::Struct(fields.clone()) },
                );
                let as_key = as_option(key);
                let as_value = as_option(value);
                let keys = self.encode(key);
                let map_values = self.encode(value);
                quote! {
                    let nulls = #nulls(&values);
                    let offsets = #offsets::<i32>(
                        values.iter().map(|value| value.map_or(0, |value| value.len()))
                    )?;
                    let entries: Vec<_> = values.into_iter().flatten().flatten().collect();
                    let keys = {
                        let values: Vec<_> =
                            entries.iter().map(|entry| &entry.0).map(#as_key).collect();
                        #keys
                    };
                    let map_values = {
                        let values: Vec<_> =
                            entries.iter().map(|entry| &entry.1).map(#as_value).collect();
                        #map_values
                    };
                    let fields = #fields;
                    ::std::sync::Arc::new(#array::try_new(
                        ::std::sync::Arc::new(#entries),
                        offsets,
                        ::arrow::array::StructArray::try_new(fields, vec![keys, map_values], None)?,
                        nulls,
                        false,
                    )?) as #array_ref
                }
            }
            Shape::Dictionary { key, value } => {
                let dictionary = self.support(Support::Dictionary);
                let key = format_ident!("{key}Type");
                let value = self.encode(value);
                quote! {
                    let array = { #value };
                    #dictionary::<::arrow::datatypes::#key>(&array)?
                }
            }
            Shape::Struct { record, .. } => {
                let nulls = self.support(Support::Nulls);
                quote! {
                    ::std::sync::Arc::new(#array::try_new(
                        #record::fields(), #record::arrays(&values)?, #nulls(&values),
                    )?) as #array_ref
                }
            }
            Shape::Union { name } => quote! { #name::array(&values)? },
        }
    }

    /// The struct with the arrays of all columns, which also reads the rows.
    fn columns(&mut self, record: &Record) -> TokenStream {
        let Record {
            name: record_name,
            columns_name,
            path,
            schema_metadata,
            members,
        } = record;
        let error = error();
        let column = (!members.is_empty()).then(|| self.support(Support::Column));
        let doc = format!(" The columns of `{path}` as Arrow arrays.");
        let (source, source_doc) = match schema_metadata {
            Some(_) => (
                quote! { ::arrow::array::RecordBatch },
                " Finds the columns by name. The batch may have more columns.",
            ),
            None => (
                quote! { ::arrow::array::StructArray },
                " Finds the columns by name. The array may have more columns.",
            ),
        };
        let names: Vec<_> = members.iter().map(|member| &member.name).collect();
        let arrays: Vec<_> = members
            .iter()
            .map(|member| array_type(&member.slot.shape))
            .collect();
        let lookups = members.iter().map(|Member { name, slot }| {
            let (column_name, path) = (slot.field.name(), &slot.path);
            let expected = type_text::format(slot.field.data_type());
            let readable = readable(slot);
            quote! {
                #name: #column(
                    source.column_by_name(#column_name), #path, #expected,
                    |data_type| matches!(data_type, #readable),
                )?
            }
        });

        let columns: Vec<_> = (0..members.len())
            .map(|index| format_ident!("column_{index}"))
            .collect();
        let decoded: Vec<_> = members
            .iter()
            .map(|Member { name, slot }| {
                let decoded = self.decode(slot);
                quote! {{ let array = self.#name; #decoded }.into_iter()}
            })
            .collect();
        let values: Vec<_> = members
            .iter()
            .zip(&columns)
            .map(|(Member { slot, .. }, column)| {
                if slot.is_optional() {
                    quote! { #column }
                } else {
                    let required = self.support(Support::Required);
                    let path = &slot.path;
                    quote! { #required(#column, #path)? }
                }
            })
            .collect();
        // Without members there is nothing that borrows from the source.
        let (lifetime, source_name) = if members.is_empty() {
            (TokenStream::new(), ident("_source"))
        } else {
            (quote! { <'a> }, ident("source"))
        };
        let source_reference = if members.is_empty() {
            quote! { &#source }
        } else {
            quote! { &'a #source }
        };
        quote! {
            #[doc = #doc]
            #[allow(dead_code)]
            #[derive(Debug, Clone, Copy)]
            pub struct #columns_name #lifetime { #(pub #names: &'a #arrays,)* }

            #[allow(dead_code)]
            impl #lifetime #columns_name #lifetime {
                #[doc = #source_doc]
                pub fn try_new(#source_name: #source_reference) -> Result<Self, #error> {
                    Ok(Self { #(#lookups,)* })
                }

                fn rows(
                    &self,
                    len: usize,
                    nulls: Option<&::arrow::buffer::NullBuffer>,
                ) -> Result<Vec<Option<#record_name>>, #error> {
                    #(let mut #columns = #decoded;)*
                    let mut rows = Vec::with_capacity(len);
                    for index in 0..len {
                        #(let #columns = #columns.next().flatten();)*
                        rows.push(if nulls.is_some_and(|nulls| nulls.is_null(index)) {
                            None
                        } else {
                            Some(#record_name { #(#names: #values,)* })
                        });
                    }
                    Ok(rows)
                }
            }
        }
    }

    /// Statements and a final expression that turn the array of a child,
    /// which `child` refers to, into a `Vec<Option<T>>`.
    fn decode_child(&mut self, child: TokenStream, slot: &Slot) -> TokenStream {
        let column = self.support(Support::Column);
        let array = array_type(&slot.shape);
        let path = &slot.path;
        let expected = type_text::format(slot.field.data_type());
        let readable = readable(slot);
        let decoded = self.decode(slot);
        quote! {
            let array = #column::<#array>(
                Some(#child), #path, #expected, |data_type| matches!(data_type, #readable),
            )?;
            #decoded
        }
    }

    /// A function from an `Option` to the stored value.
    fn stored(&mut self, slot: &Slot) -> TokenStream {
        if slot.is_optional() {
            quote! { Ok }
        } else {
            let required = self.support(Support::Required);
            let path = &slot.path;
            quote! { |value| #required(value, #path) }
        }
    }

    /// Statements and a final expression that turn `array` into a
    /// `Vec<Option<T>>`.
    fn decode(&mut self, slot: &Slot) -> TokenStream {
        let trait_import = quote! { use ::arrow::array::Array; };
        match &slot.shape {
            Shape::Null => quote! { #trait_import vec![Some(()); array.len()] },
            Shape::Boolean | Shape::Primitive { .. } => {
                quote! { array.iter().collect::<Vec<_>>() }
            }
            Shape::Text { .. } => {
                quote! { array.iter().map(|value| value.map(str::to_owned)).collect::<Vec<_>>() }
            }
            Shape::Bytes { .. } => {
                quote! { array.iter().map(|value| value.map(<[u8]>::to_vec)).collect::<Vec<_>>() }
            }
            Shape::FixedBytes { .. } => quote! {
                array
                    .iter()
                    .map(|value| value.map(TryInto::try_into).transpose())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| ::arrow::error::ArrowError::from_external_error(Box::new(error)))?
            },
            Shape::List { item, .. } => {
                let split = self.support(Support::Split);
                let items = self.decode_child(quote! { &items }, item);
                let stored = self.stored(item);
                quote! {
                    #trait_import
                    let offsets = array.offsets();
                    let start = offsets[0] as usize;
                    let end = offsets[array.len()] as usize;
                    let items = array.values().slice(start, end - start);
                    let items = { #items };
                    #split(items, offsets.lengths(), array.nulls(), #stored)?
                }
            }
            Shape::FixedList { item, size } => {
                let split = self.support(Support::Split);
                let mismatch = self.support(Support::Mismatch);
                let size = Literal::usize_unsuffixed(*size);
                let items = self.decode_child(quote! { array.values() }, item);
                let stored = self.stored(item);
                let path = &slot.path;
                let expected = type_text::format(slot.field.data_type());
                quote! {
                    #trait_import
                    let items = { #items };
                    #split(items, (0..array.len()).map(|_| #size), array.nulls(), #stored)?
                        .into_iter()
                        .map(|list| list.map(TryInto::try_into).transpose())
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| #mismatch(#path, #expected, array.data_type()))?
                }
            }
            Shape::Map { key, value, .. } => {
                let split = self.support(Support::Split);
                let keys = self.decode_child(quote! { &keys }, key);
                let map_values = self.decode_child(quote! { &map_values }, value);
                let mut stored = |name: &str, slot: &Slot| {
                    let name = ident(name);
                    if slot.is_optional() {
                        quote! { #name }
                    } else {
                        let required = self.support(Support::Required);
                        let path = &slot.path;
                        quote! { #required(#name, #path)? }
                    }
                };
                let stored_key = stored("key", key);
                let stored_value = stored("value", value);
                quote! {
                    #trait_import
                    let offsets = array.offsets();
                    let start = offsets[0] as usize;
                    let end = offsets[array.len()] as usize;
                    let keys = array.keys().slice(start, end - start);
                    let map_values = array.values().slice(start, end - start);
                    let keys = { #keys };
                    let map_values = { #map_values };
                    let entries = keys.into_iter().zip(map_values).collect();
                    #split(entries, offsets.lengths(), array.nulls(), |(key, value)| {
                        Ok((#stored_key, #stored_value))
                    })?
                }
            }
            Shape::Dictionary { value, .. } => {
                let distinct = self.decode_child(quote! { array.values() }, value);
                let distinct_value = duplicate(quote! { distinct[key as usize] }, &value.shape);
                quote! {
                    let distinct = { #distinct };
                    array
                        .keys()
                        .iter()
                        .map(|key| key.and_then(|key| #distinct_value))
                        .collect::<Vec<_>>()
                }
            }
            Shape::Struct { columns, .. } => quote! {
                #trait_import
                #columns::try_new(array)?.rows(array.len(), array.nulls())?
            },
            Shape::Union { name } => quote! { #name::values(array)? },
        }
    }

    fn union(&mut self, union: &Union) -> TokenStream {
        let Union {
            name,
            path,
            members,
        } = union;
        let (array_ref, error) = (array_ref(), error());
        let doc = format!(" A value of the union column `{path}`.");
        let variants: Vec<_> = members.iter().map(|member| &member.name).collect();
        let variant_docs = members.iter().map(|member| member_doc(&member.slot));
        let variant_types = members.iter().map(|member| slot_type(&member.slot));
        let fields = members.iter().map(|member| field(&member.slot));
        // A union has at most 128 members.
        let ids: Vec<_> = (0_u8..)
            .take(members.len())
            .map(Literal::u8_unsuffixed)
            .collect();
        let columns: Vec<_> = (0..members.len())
            .map(|index| format_ident!("column_{index}"))
            .collect();
        let as_options = members.iter().map(|member| {
            if member.slot.is_optional() {
                quote! { value.as_ref() }
            } else {
                quote! { Some(value) }
            }
        });
        let encoded: Vec<_> = members
            .iter()
            .map(|member| self.encode(&member.slot))
            .collect();
        let decoded: Vec<_> = members
            .iter()
            .map(|member| self.decode_child(quote! { array.child(id) }, &member.slot))
            .collect();
        let paths: Vec<_> = members.iter().map(|member| &member.slot.path).collect();
        let names = members.iter().map(|member| member.slot.field.name());
        let member_ids: Vec<_> = (0..members.len())
            .map(|index| format_ident!("id_{index}"))
            .collect();
        let values: Vec<_> = members
            .iter()
            .zip(&columns)
            .map(|(member, column)| {
                let value = duplicate(
                    quote! { #column[array.value_offset(index)] },
                    &member.slot.shape,
                );
                if member.slot.is_optional() {
                    value
                } else {
                    let required = self.support(Support::Required);
                    let path = &member.slot.path;
                    quote! { #required(#value, #path)? }
                }
            })
            .collect();
        quote! {
            #[doc = #doc]
            #[allow(dead_code)]
            #[derive(Debug, Clone, PartialEq)]
            pub enum #name { #(#[doc = #variant_docs] #variants(#variant_types),)* }

            #[allow(dead_code)]
            impl #name {
                fn fields() -> ::arrow::datatypes::UnionFields {
                    [#((#ids, ::std::sync::Arc::new(#fields))),*].into_iter().collect()
                }

                fn array(values: &[Option<&Self>]) -> Result<#array_ref, #error> {
                    let mut ids: Vec<i8> = Vec::with_capacity(values.len());
                    let mut offsets = Vec::with_capacity(values.len());
                    #(let mut #columns = Vec::new();)*
                    for value in values {
                        let offset = match value {
                            #(Some(Self::#variants(value)) => {
                                ids.push(#ids);
                                #columns.push(#as_options);
                                #columns.len() - 1
                            })*
                            // Only below a null parent.
                            None => {
                                ids.push(0);
                                column_0.push(None);
                                column_0.len() - 1
                            }
                        };
                        offsets.push(
                            i32::try_from(offset).map_err(|_| #error::OffsetOverflowError(offset))?,
                        );
                    }
                    #(let #columns = { let values = #columns; #encoded };)*
                    let columns = vec![#(#columns),*];
                    Ok(::std::sync::Arc::new(::arrow::array::UnionArray::try_new(
                        Self::fields(), ids.into(), Some(offsets.into()), columns,
                    )?))
                }

                fn values(
                    array: &::arrow::array::UnionArray,
                ) -> Result<Vec<Option<Self>>, #error> {
                    use ::arrow::array::Array;
                    let id_of = |name: &str, path: &str| {
                        array
                            .fields()
                            .iter()
                            .find(|(_, field)| field.name() == name)
                            .map(|(id, _)| id)
                            .ok_or_else(|| #error::SchemaError(format!("column '{path}' is missing")))
                    };
                    #(let #member_ids = id_of(#names, #paths)?;)*
                    #(let #columns = { let id = #member_ids; #decoded };)*
                    (0..array.len())
                        .map(|index| {
                            let id = array.type_id(index);
                            #(if id == #member_ids {
                                return Ok(Some(Self::#variants(#values)));
                            })*
                            Err(#error::SchemaError(format!(
                                "column '{}' has a value of an unknown member", #path
                            )))
                        })
                        .collect()
                }
            }
        }
    }
}

fn member_doc(slot: &Slot) -> String {
    let data_type = type_text::format(slot.field.data_type());
    format!(" Column `{}`: `{data_type}`", slot.field.name())
}

/// What only the row type of a schema has.
fn schema_methods(record: &Record, schema_metadata: &Metadata) -> TokenStream {
    let columns = &record.columns_name;
    let error = error();
    let fields = fields(record.members.iter().map(|member| &member.slot));
    let schema = quote! { ::arrow::datatypes::Schema };
    let schema = if schema_metadata.is_empty() {
        quote! { #schema::new(fields) }
    } else {
        let metadata = metadata(schema_metadata);
        quote! { #schema::new_with_metadata(fields, #metadata) }
    };
    quote! {
        pub fn schema() -> ::arrow::datatypes::SchemaRef {
            let fields = #fields;
            ::std::sync::Arc::new(#schema)
        }

        pub fn to_record_batch(rows: &[Self]) -> Result<::arrow::array::RecordBatch, #error> {
            let options =
                ::arrow::array::RecordBatchOptions::new().with_row_count(Some(rows.len()));
            let rows: Vec<_> = rows.iter().map(Some).collect();
            ::arrow::array::RecordBatch::try_new_with_options(
                Self::schema(), Self::arrays(&rows)?, &options,
            )
        }

        /// Reads all rows. The batch may have more columns, in any order.
        pub fn from_record_batch(
            batch: &::arrow::array::RecordBatch,
        ) -> Result<Vec<Self>, #error> {
            let rows = #columns::try_new(batch)?.rows(batch.num_rows(), None)?;
            Ok(rows.into_iter().flatten().collect())
        }
    }
}

fn struct_methods(record: &Record) -> TokenStream {
    let fields = fields(record.members.iter().map(|member| &member.slot));
    quote! {
        fn fields() -> ::arrow::datatypes::Fields {
            #fields
        }
    }
}
