//! Reads the YAML schema language.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use arrow_schema::{DataType, Field, Schema};
use serde::de::value::MapAccessDeserializer;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::type_text;

const LANGUAGE_VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    schemas: Vec<SchemaSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemaSource {
    name: String,
    #[serde(default)]
    metadata: BTreeMap<String, String>,
    fields: Vec<FieldSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldSource {
    name: String,
    #[serde(rename = "type")]
    field_type: TypeSource,
    #[serde(default = "nullable_unless_stated")]
    nullable: bool,
    #[serde(default)]
    metadata: BTreeMap<String, String>,
}

fn nullable_unless_stated() -> bool {
    true
}

enum TypeSource {
    Text(String),
    Struct(StructSource),
}

/// Unlike an untagged enum, this says what is wrong inside of a struct.
impl<'de> Deserialize<'de> for TypeSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TypeVisitor;

        impl<'de> Visitor<'de> for TypeVisitor {
            type Value = TypeSource;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("the name of a type or a mapping with the key `struct`")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<TypeSource, E> {
                Ok(TypeSource::Text(text.to_string()))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<TypeSource, A::Error> {
                StructSource::deserialize(MapAccessDeserializer::new(map)).map(TypeSource::Struct)
            }
        }

        deserializer.deserialize_any(TypeVisitor)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StructSource {
    #[serde(rename = "struct")]
    fields: Vec<FieldSource>,
}

/// A schema and the name it has in its file, for example `shop.Order`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedSchema {
    pub name: String,
    pub schema: Schema,
}

/// One thing that is wrong with a schema file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    /// Line and column, both from 1, if the file is not well-formed.
    pub location: Option<(usize, usize)>,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((line, column)) = self.location {
            write!(formatter, "{line}:{column}: ")?;
        }
        formatter.write_str(&self.message)
    }
}

/// Everything that is wrong with a schema file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub problems: Vec<Problem>,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, problem) in self.problems.iter().enumerate() {
            if index > 0 {
                formatter.write_str("\n")?;
            }
            problem.fmt(formatter)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

/// Reads a schema file. JSON is a subset of YAML, so it is accepted too.
pub fn parse(content: &[u8]) -> Result<Vec<NamedSchema>, ParseError> {
    let file: File = serde_norway::from_slice(content).map_err(|error| ParseError {
        problems: vec![Problem {
            message: error.to_string(),
            location: error
                .location()
                .map(|location| (location.line(), location.column())),
        }],
    })?;

    let mut problems = Vec::new();
    if file.version != LANGUAGE_VERSION {
        problems.push(format!(
            "unsupported version {}; the only version is {LANGUAGE_VERSION}",
            file.version
        ));
    }
    let mut names = BTreeSet::new();
    let mut schemas = Vec::new();
    for source in file.schemas {
        if !is_valid_name(&source.name) {
            problems.push(format!(
                "invalid schema name '{}'; use letters, digits and '_', with '.' between parts",
                source.name
            ));
            continue;
        }
        if !names.insert(source.name.clone()) {
            problems.push(format!("duplicate schema '{}'", source.name));
            continue;
        }
        let fields = read_fields(&source.name, source.fields, &mut problems);
        schemas.push(NamedSchema {
            name: source.name,
            schema: Schema::new_with_metadata(
                fields,
                source.metadata.into_iter().collect::<HashMap<_, _>>(),
            ),
        });
    }
    if problems.is_empty() {
        return Ok(schemas);
    }
    Err(ParseError {
        problems: problems
            .into_iter()
            .map(|message| Problem {
                message,
                location: None,
            })
            .collect(),
    })
}

fn is_valid_name(name: &str) -> bool {
    name.split('.').all(|part| {
        !part.is_empty()
            && !part.starts_with(|first: char| first.is_ascii_digit())
            && part
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}

fn read_fields(owner: &str, sources: Vec<FieldSource>, problems: &mut Vec<String>) -> Vec<Field> {
    let mut names = BTreeSet::new();
    let mut fields = Vec::new();
    for source in sources {
        if source.name.is_empty() {
            problems.push(format!("'{owner}' has a field without a name"));
            continue;
        }
        let path = format!("{owner}.{}", source.name);
        if !names.insert(source.name.clone()) {
            problems.push(format!("duplicate field '{path}'"));
            continue;
        }
        let data_type = match source.field_type {
            TypeSource::Text(text) => match type_text::parse(&text) {
                Ok(data_type) => data_type,
                Err(problem) => {
                    problems.push(format!("field '{path}': {problem}"));
                    continue;
                }
            },
            TypeSource::Struct(StructSource { fields }) if fields.is_empty() => {
                problems.push(format!("field '{path}': struct without fields"));
                continue;
            }
            TypeSource::Struct(StructSource { fields }) => {
                DataType::Struct(read_fields(&path, fields, problems).into())
            }
        };
        if data_type == DataType::Null && !source.nullable {
            problems.push(format!("field '{path}': a null column must be nullable"));
            continue;
        }
        fields.push(
            Field::new(source.name, data_type, source.nullable)
                .with_metadata(source.metadata.into_iter().collect::<HashMap<_, _>>()),
        );
    }
    fields
}

#[cfg(test)]
mod tests;
