//! Decides which Rust types a set of schemas gets.

use std::collections::BTreeMap;

use arrow_schema::{DataType, Field, Fields, Metadata, UnionMode};
use heck::ToUpperCamelCase;
use proc_macro2::Ident;

use super::names::Names;
use super::UnsupportedType;
use crate::language::NamedSchema;
use crate::type_text;

/// The items of one Rust module.
pub struct Module {
    pub records: Vec<Record>,
    pub unions: Vec<Union>,
    pub children: Vec<(Ident, Module)>,
}

/// A struct with one field for every column.
pub struct Record {
    pub name: Ident,
    pub columns_name: Ident,
    /// The schema name or the path of the struct column.
    pub path: String,
    /// The metadata of the schema. A struct column has none of its own.
    pub schema_metadata: Option<Metadata>,
    pub members: Vec<Member>,
}

/// An enum with one variant for every member.
pub struct Union {
    pub name: Ident,
    pub path: String,
    pub members: Vec<Member>,
}

/// A field of a record or a variant of a union.
pub struct Member {
    pub name: Ident,
    pub slot: Slot,
}

/// A place that holds values of one Arrow field.
pub struct Slot {
    pub path: String,
    pub field: Field,
    pub shape: Shape,
}

impl Slot {
    /// Whether the Rust type is an `Option`. The null type has only one
    /// value and a union keeps its nulls in its members.
    pub fn is_optional(&self) -> bool {
        self.field.is_nullable() && !matches!(self.shape, Shape::Null | Shape::Union { .. })
    }
}

pub enum Shape {
    Null,
    Boolean,
    /// A type of `arrow::datatypes` without the suffix `Type`.
    Primitive {
        name: String,
        native: Native,
    },
    Text {
        large: bool,
    },
    Bytes {
        large: bool,
    },
    FixedBytes {
        width: usize,
    },
    List {
        large: bool,
        item: Box<Slot>,
    },
    FixedList {
        item: Box<Slot>,
        size: usize,
    },
    Map {
        entries: Field,
        key: Box<Slot>,
        value: Box<Slot>,
    },
    Dictionary {
        /// The key type of `arrow::datatypes` without the suffix `Type`.
        key: String,
        value: Box<Slot>,
    },
    Struct {
        record: Ident,
        columns: Ident,
    },
    Union {
        name: Ident,
    },
}

/// The Rust type of a primitive value.
pub enum Native {
    /// A type of the language.
    Core(&'static str),
    /// A type of `arrow::datatypes`.
    Arrow(&'static str),
    /// The `Native` type of the Arrow type, which `arrow` does not export.
    Associated,
}

#[derive(Default)]
struct Tree<'a> {
    schemas: Vec<(&'a str, &'a NamedSchema)>,
    children: BTreeMap<&'a str, Tree<'a>>,
}

pub fn plan(schemas: &[NamedSchema]) -> Result<Module, UnsupportedType> {
    let mut root = Tree::default();
    for schema in schemas {
        let mut tree = &mut root;
        let mut parts = schema.name.split('.').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                tree = tree.children.entry(part).or_default();
            } else {
                tree.schemas.push((part, schema));
            }
        }
    }
    module(root)
}

fn module(tree: Tree<'_>) -> Result<Module, UnsupportedType> {
    let mut planner = Planner {
        names: Names::for_module(),
        records: Vec::new(),
        unions: Vec::new(),
    };
    // Schemas choose their names before the types of their columns do.
    let named: Vec<_> = tree
        .schemas
        .iter()
        .map(|(name, schema)| (planner.names.record("", name), schema))
        .collect();
    let children: Vec<_> = tree
        .children
        .into_iter()
        .map(|(name, child)| (planner.names.snake(name), child))
        .collect();
    for ((name, columns_name), named) in named {
        planner.record(
            name,
            columns_name,
            named.name.clone(),
            Some(named.schema.metadata().clone()),
            named.schema.fields(),
        )?;
    }
    Ok(Module {
        records: planner.records,
        unions: planner.unions,
        children: children
            .into_iter()
            .map(|(name, child)| Ok((name, module(child)?)))
            .collect::<Result<_, _>>()?,
    })
}

struct Planner {
    names: Names,
    records: Vec<Record>,
    unions: Vec<Union>,
}

/// Where a type occurs: the start of the names of the types it needs, and its
/// path for messages.
struct Place<'a> {
    prefix: &'a str,
    name: &'a str,
    path: &'a str,
}

impl Planner {
    fn record(
        &mut self,
        name: Ident,
        columns_name: Ident,
        path: String,
        schema_metadata: Option<Metadata>,
        fields: &Fields,
    ) -> Result<(), UnsupportedType> {
        // Keeps the record in front of the types of its columns.
        let position = self.records.len();
        self.records.push(Record {
            name: name.clone(),
            columns_name,
            path: path.clone(),
            schema_metadata,
            members: Vec::new(),
        });
        let mut names = Names::default();
        let members = fields
            .iter()
            .map(|field| {
                Ok(Member {
                    name: names.snake(field.name()),
                    slot: self.member(&name.to_string(), &path, field)?,
                })
            })
            .collect::<Result<_, _>>()?;
        self.records[position].members = members;
        Ok(())
    }

    fn member(
        &mut self,
        owner: &str,
        owner_path: &str,
        field: &Field,
    ) -> Result<Slot, UnsupportedType> {
        let path = format!("{owner_path}.{}", field.name());
        self.slot(
            Place {
                prefix: owner,
                name: field.name(),
                path: &path,
            },
            field,
        )
    }

    fn slot(&mut self, place: Place<'_>, field: &Field) -> Result<Slot, UnsupportedType> {
        let shape = self.shape(&place, field.data_type())?;
        Ok(Slot {
            path: place.path.to_string(),
            field: field.clone(),
            shape,
        })
    }

    /// A slot inside the column at `place`. Its types are named after the
    /// column; `kind` tells the two sides of a map apart.
    fn inner(
        &mut self,
        place: &Place<'_>,
        kind: &str,
        field: &Field,
    ) -> Result<Box<Slot>, UnsupportedType> {
        let name = format!("{}{kind}", place.name.to_upper_camel_case());
        let path = format!("{}.{}", place.path, field.name());
        self.slot(
            Place {
                prefix: place.prefix,
                name: &name,
                path: &path,
            },
            field,
        )
        .map(Box::new)
    }

    fn shape(&mut self, place: &Place<'_>, data_type: &DataType) -> Result<Shape, UnsupportedType> {
        let unsupported = |reason: &'static str| UnsupportedType {
            path: place.path.to_string(),
            data_type: type_text::format(data_type),
            reason,
        };
        if let Some((name, native)) = primitive(data_type) {
            return Ok(Shape::Primitive { name, native });
        }
        Ok(match data_type {
            DataType::Null => Shape::Null,
            DataType::Boolean => Shape::Boolean,
            DataType::Utf8 => Shape::Text { large: false },
            DataType::LargeUtf8 => Shape::Text { large: true },
            DataType::Binary => Shape::Bytes { large: false },
            DataType::LargeBinary => Shape::Bytes { large: true },
            DataType::FixedSizeBinary(width) => Shape::FixedBytes {
                width: usize::try_from(*width).map_err(|_| unsupported("the width is negative"))?,
            },
            DataType::List(item) => Shape::List {
                large: false,
                item: self.inner(place, "", item)?,
            },
            DataType::LargeList(item) => Shape::List {
                large: true,
                item: self.inner(place, "", item)?,
            },
            DataType::FixedSizeList(item, size) => Shape::FixedList {
                item: self.inner(place, "", item)?,
                size: usize::try_from(*size).map_err(|_| unsupported("the size is negative"))?,
            },
            DataType::Map(_, true) => return Err(unsupported("sorted keys")),
            DataType::Map(entries, false) => {
                let (key, value) = type_text::map_parts(entries)
                    .ok_or_else(|| unsupported("the entries are not a key and a value"))?;
                Shape::Map {
                    entries: entries.as_ref().clone(),
                    key: self.inner(place, "Key", key)?,
                    value: self.inner(place, "Value", value)?,
                }
            }
            DataType::Dictionary(key, value) => {
                let key = match primitive(key) {
                    Some((name, _)) if key.is_dictionary_key_type() => name,
                    _ => return Err(unsupported("the index is not an integer")),
                };
                if !can_be_distinct(value) {
                    return Err(unsupported("the values cannot be compared"));
                }
                Shape::Dictionary {
                    key,
                    value: self.inner(
                        place,
                        "",
                        &Field::new("values", value.as_ref().clone(), true),
                    )?,
                }
            }
            DataType::Struct(fields) if fields.is_empty() => {
                return Err(unsupported("a struct without fields"))
            }
            DataType::Struct(fields) => {
                let (record, columns) = self.names.record(place.prefix, place.name);
                self.record(
                    record.clone(),
                    columns.clone(),
                    place.path.to_string(),
                    None,
                    fields,
                )?;
                Shape::Struct { record, columns }
            }
            DataType::Union(fields, UnionMode::Dense) if !fields.is_empty() => {
                let name = self.names.camel(place.prefix, place.name);
                let mut names = Names::default();
                let mut members = Vec::new();
                for (id, field) in fields.iter() {
                    if usize::try_from(id) != Ok(members.len()) {
                        return Err(unsupported("the type ids do not count up from 0"));
                    }
                    members.push(Member {
                        name: names.camel("", field.name()),
                        slot: self.member(&name.to_string(), place.path, field)?,
                    });
                }
                self.unions.push(Union {
                    name: name.clone(),
                    path: place.path.to_string(),
                    members,
                });
                Shape::Union { name }
            }
            DataType::Union(..) => return Err(unsupported("an empty or sparse union")),
            _ => return Err(unsupported("the schema language does not have this type")),
        })
    }
}

/// Whether the row format of `arrow`, which finds the distinct values of a
/// dictionary, has the type.
fn can_be_distinct(data_type: &DataType) -> bool {
    match data_type {
        DataType::Null | DataType::Map(..) | DataType::Union(..) => false,
        DataType::List(item) | DataType::LargeList(item) | DataType::FixedSizeList(item, _) => {
            can_be_distinct(item.data_type())
        }
        DataType::Struct(fields) => fields
            .iter()
            .all(|field| can_be_distinct(field.data_type())),
        DataType::Dictionary(_, value) => !value.is_nested() && can_be_distinct(value),
        _ => true,
    }
}

fn primitive(data_type: &DataType) -> Option<(String, Native)> {
    let (name, native) = match data_type {
        DataType::Int8 => ("Int8", Native::Core("i8")),
        DataType::Int16 => ("Int16", Native::Core("i16")),
        DataType::Int32 => ("Int32", Native::Core("i32")),
        DataType::Int64 => ("Int64", Native::Core("i64")),
        DataType::UInt8 => ("UInt8", Native::Core("u8")),
        DataType::UInt16 => ("UInt16", Native::Core("u16")),
        DataType::UInt32 => ("UInt32", Native::Core("u32")),
        DataType::UInt64 => ("UInt64", Native::Core("u64")),
        DataType::Float16 => ("Float16", Native::Associated),
        DataType::Float32 => ("Float32", Native::Core("f32")),
        DataType::Float64 => ("Float64", Native::Core("f64")),
        DataType::Date32 => ("Date32", Native::Core("i32")),
        DataType::Date64 => ("Date64", Native::Core("i64")),
        DataType::Decimal128(..) => ("Decimal128", Native::Core("i128")),
        DataType::Decimal256(..) => ("Decimal256", Native::Arrow("i256")),
        DataType::Time32(unit) => return Some((format!("Time32{unit:?}"), Native::Core("i32"))),
        DataType::Time64(unit) => return Some((format!("Time64{unit:?}"), Native::Core("i64"))),
        DataType::Timestamp(unit, _) => {
            return Some((format!("Timestamp{unit:?}"), Native::Core("i64")))
        }
        DataType::Duration(unit) => {
            return Some((format!("Duration{unit:?}"), Native::Core("i64")))
        }
        DataType::Interval(unit) => {
            let native = match unit {
                arrow_schema::IntervalUnit::YearMonth => Native::Core("i32"),
                arrow_schema::IntervalUnit::DayTime => Native::Arrow("IntervalDayTime"),
                arrow_schema::IntervalUnit::MonthDayNano => Native::Arrow("IntervalMonthDayNano"),
            };
            return Some((format!("Interval{unit:?}"), native));
        }
        _ => return None,
    };
    Some((name.to_string(), native))
}
