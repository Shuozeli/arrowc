//! The text form of Arrow types, for example `list<timestamp[us, UTC]>`.

use std::sync::Arc;

use arrow_schema::{DataType, Field, Fields, IntervalUnit, TimeUnit, UnionFields, UnionMode};

const MAX_NESTING: usize = 64;

/// Parses the text of a type, for example `map<utf8, list<int32>>`.
pub fn parse(text: &str) -> Result<DataType, String> {
    let mut parser = Parser { text, position: 0 };
    let data_type = parser.data_type(0)?;
    parser.skip_spaces();
    if parser.position < text.len() {
        return Err(format!(
            "unexpected '{}' after type '{}'",
            &text[parser.position..],
            text[..parser.position].trim()
        ));
    }
    Ok(data_type)
}

struct Parser<'a> {
    text: &'a str,
    position: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.position..]
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        self.position += rest.len() - rest.trim_start().len();
    }

    fn accept(&mut self, token: char) -> bool {
        self.skip_spaces();
        let found = self.rest().starts_with(token);
        if found {
            self.position += token.len_utf8();
        }
        found
    }

    fn expect(&mut self, token: char) -> Result<(), String> {
        if self.accept(token) {
            return Ok(());
        }
        Err(match self.rest().chars().next() {
            Some(found) => format!("expected '{token}' but found '{found}' in '{}'", self.text),
            None => format!("expected '{token}' at the end of '{}'", self.text),
        })
    }

    /// The trimmed text up to one of the delimiters, which stays unread.
    fn until(&mut self, delimiters: &[char]) -> &'a str {
        let rest = self.rest();
        let end = rest.find(delimiters).unwrap_or(rest.len());
        self.position += end;
        rest[..end].trim()
    }

    fn integer<T: std::str::FromStr>(&mut self, what: &str) -> Result<T, String> {
        let text = self.until(&[',', ')', '>', ']']);
        text.parse()
            .map_err(|_| format!("invalid {what} '{text}' in '{}'", self.text))
    }

    fn data_type(&mut self, depth: usize) -> Result<DataType, String> {
        if depth > MAX_NESTING {
            return Err(format!("type is nested deeper than {MAX_NESTING} levels"));
        }
        self.skip_spaces();
        let name = self.until(&['<', '>', '[', ']', '(', ')', ',', ':']);
        match name {
            "list" => Ok(DataType::List(self.element(depth)?)),
            "large_list" => Ok(DataType::LargeList(self.element(depth)?)),
            "fixed_size_list" => {
                let element = self.element(depth)?;
                self.expect('(')?;
                let size: i32 = self.integer("list size")?;
                self.expect(')')?;
                if size <= 0 {
                    return Err(format!("list size must be positive, got {size}"));
                }
                Ok(DataType::FixedSizeList(element, size))
            }
            "map" => {
                self.expect('<')?;
                let key = self.data_type(depth + 1)?;
                self.expect(',')?;
                let value = self.data_type(depth + 1)?;
                self.expect('>')?;
                if key == DataType::Null {
                    return Err("map keys cannot be null".to_string());
                }
                Ok(map(key, value))
            }
            "dictionary" => {
                self.expect('<')?;
                let index = self.data_type(depth + 1)?;
                self.expect(',')?;
                let value = self.data_type(depth + 1)?;
                self.expect('>')?;
                if !index.is_dictionary_key_type() {
                    return Err("dictionary index must be an integer type".to_string());
                }
                Ok(DataType::Dictionary(Box::new(index), Box::new(value)))
            }
            "struct" => Ok(DataType::Struct(self.named_fields(depth)?.into())),
            "union" => {
                let fields = self.named_fields(depth)?;
                let last_id = i8::try_from(fields.len() - 1)
                    .map_err(|_| "union has more than 128 members".to_string())?;
                let fields: UnionFields = (0..=last_id)
                    .zip(fields)
                    .map(|(id, field)| (id, Arc::new(field)))
                    .collect();
                Ok(DataType::Union(fields, UnionMode::Dense))
            }
            "timestamp" => {
                self.expect('[')?;
                let unit = self.time_unit()?;
                let zone = if self.accept(',') {
                    let zone = self.until(&[']']);
                    if zone.is_empty() {
                        return Err("timestamp has an empty time zone".to_string());
                    }
                    Some(zone.into())
                } else {
                    None
                };
                self.expect(']')?;
                Ok(DataType::Timestamp(unit, zone))
            }
            "duration" => Ok(DataType::Duration(self.bracketed_unit()?)),
            "time32" => match self.bracketed_unit()? {
                unit @ (TimeUnit::Second | TimeUnit::Millisecond) => Ok(DataType::Time32(unit)),
                _ => Err("time32 must have the unit s or ms".to_string()),
            },
            "time64" => match self.bracketed_unit()? {
                unit @ (TimeUnit::Microsecond | TimeUnit::Nanosecond) => Ok(DataType::Time64(unit)),
                _ => Err("time64 must have the unit us or ns".to_string()),
            },
            "interval" => {
                self.expect('[')?;
                let unit = match self.until(&[']']) {
                    "year_month" => IntervalUnit::YearMonth,
                    "day_time" => IntervalUnit::DayTime,
                    "month_day_nano" => IntervalUnit::MonthDayNano,
                    unit => return Err(format!("unknown interval unit '{unit}'")),
                };
                self.expect(']')?;
                Ok(DataType::Interval(unit))
            }
            "decimal128" => {
                let (precision, scale) = self.decimal(38)?;
                Ok(DataType::Decimal128(precision, scale))
            }
            "decimal256" => {
                let (precision, scale) = self.decimal(76)?;
                Ok(DataType::Decimal256(precision, scale))
            }
            "fixed_size_binary" => {
                self.expect('(')?;
                let width: i32 = self.integer("byte width")?;
                self.expect(')')?;
                if width <= 0 {
                    return Err(format!("byte width must be positive, got {width}"));
                }
                Ok(DataType::FixedSizeBinary(width))
            }
            _ => bare(name),
        }
    }

    fn element(&mut self, depth: usize) -> Result<Arc<Field>, String> {
        self.expect('<')?;
        let element = self.data_type(depth + 1)?;
        self.expect('>')?;
        Ok(list_item(element))
    }

    fn named_fields(&mut self, depth: usize) -> Result<Vec<Field>, String> {
        self.expect('<')?;
        let mut fields: Vec<Field> = Vec::new();
        loop {
            let name = self.until(&[':', ',', '>']);
            if name.is_empty() {
                return Err(format!("field without a name in '{}'", self.text));
            }
            if fields.iter().any(|field| field.name() == name) {
                return Err(format!("duplicate field '{name}'"));
            }
            self.expect(':')?;
            fields.push(Field::new(name, self.data_type(depth + 1)?, true));
            if !self.accept(',') {
                break;
            }
        }
        self.expect('>')?;
        Ok(fields)
    }

    fn time_unit(&mut self) -> Result<TimeUnit, String> {
        match self.until(&[',', ']']) {
            "s" | "second" => Ok(TimeUnit::Second),
            "ms" | "millisecond" => Ok(TimeUnit::Millisecond),
            "us" | "microsecond" => Ok(TimeUnit::Microsecond),
            "ns" | "nanosecond" => Ok(TimeUnit::Nanosecond),
            unit => Err(format!("unknown time unit '{unit}'")),
        }
    }

    fn bracketed_unit(&mut self) -> Result<TimeUnit, String> {
        self.expect('[')?;
        let unit = self.time_unit()?;
        self.expect(']')?;
        Ok(unit)
    }

    fn decimal(&mut self, max_precision: u8) -> Result<(u8, i8), String> {
        self.expect('(')?;
        let precision: u8 = self.integer("precision")?;
        self.expect(',')?;
        let scale: i8 = self.integer("scale")?;
        self.expect(')')?;
        if precision == 0 || precision > max_precision {
            return Err(format!(
                "decimal precision must be 1 to {max_precision}, got {precision}"
            ));
        }
        if scale < 0 || scale.unsigned_abs() > precision {
            return Err(format!(
                "decimal scale must be 0 to {precision}, got {scale}"
            ));
        }
        Ok((precision, scale))
    }
}

fn bare(name: &str) -> Result<DataType, String> {
    Ok(match name {
        "null" => DataType::Null,
        "bool" | "boolean" => DataType::Boolean,
        "int8" => DataType::Int8,
        "int16" => DataType::Int16,
        "int32" => DataType::Int32,
        "int64" => DataType::Int64,
        "uint8" => DataType::UInt8,
        "uint16" => DataType::UInt16,
        "uint32" => DataType::UInt32,
        "uint64" => DataType::UInt64,
        "float16" | "half" => DataType::Float16,
        "float32" | "float" => DataType::Float32,
        "float64" | "double" => DataType::Float64,
        "utf8" | "string" => DataType::Utf8,
        "large_utf8" | "large_string" => DataType::LargeUtf8,
        "binary" => DataType::Binary,
        "large_binary" => DataType::LargeBinary,
        "date32" => DataType::Date32,
        "date64" => DataType::Date64,
        "" => return Err("empty type".to_string()),
        _ => return Err(format!("unknown type '{name}'")),
    })
}

fn list_item(element: DataType) -> Arc<Field> {
    Arc::new(Field::new("item", element, true))
}

fn map(key: DataType, value: DataType) -> DataType {
    let entries: Fields = vec![
        Field::new("key", key, false),
        Field::new("value", value, true),
    ]
    .into();
    DataType::Map(
        Arc::new(Field::new("entries", DataType::Struct(entries), false)),
        false,
    )
}

/// Key and value of a map type.
pub(crate) fn map_parts(entries: &Field) -> Option<(&Field, &Field)> {
    match entries.data_type() {
        DataType::Struct(fields) => match fields.as_ref() {
            [key, value] => Some((key, value)),
            _ => None,
        },
        _ => None,
    }
}

fn unit_text(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Second => "s",
        TimeUnit::Millisecond => "ms",
        TimeUnit::Microsecond => "us",
        TimeUnit::Nanosecond => "ns",
    }
}

fn fields_text<'a>(fields: impl Iterator<Item = &'a Arc<Field>>) -> String {
    fields
        .map(|field| format!("{}: {}", field.name(), format(field.data_type())))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The text of a type. [`parse`] reads it back as far as the source language
/// has the type.
pub fn format(data_type: &DataType) -> String {
    match data_type {
        DataType::Null => "null".to_string(),
        DataType::Boolean => "bool".to_string(),
        DataType::Int8 => "int8".to_string(),
        DataType::Int16 => "int16".to_string(),
        DataType::Int32 => "int32".to_string(),
        DataType::Int64 => "int64".to_string(),
        DataType::UInt8 => "uint8".to_string(),
        DataType::UInt16 => "uint16".to_string(),
        DataType::UInt32 => "uint32".to_string(),
        DataType::UInt64 => "uint64".to_string(),
        DataType::Float16 => "float16".to_string(),
        DataType::Float32 => "float32".to_string(),
        DataType::Float64 => "float64".to_string(),
        DataType::Utf8 => "utf8".to_string(),
        DataType::LargeUtf8 => "large_utf8".to_string(),
        DataType::Binary => "binary".to_string(),
        DataType::LargeBinary => "large_binary".to_string(),
        DataType::Date32 => "date32".to_string(),
        DataType::Date64 => "date64".to_string(),
        DataType::FixedSizeBinary(width) => format!("fixed_size_binary({width})"),
        DataType::Decimal128(precision, scale) => format!("decimal128({precision}, {scale})"),
        DataType::Decimal256(precision, scale) => format!("decimal256({precision}, {scale})"),
        DataType::Time32(unit) => format!("time32[{}]", unit_text(*unit)),
        DataType::Time64(unit) => format!("time64[{}]", unit_text(*unit)),
        DataType::Duration(unit) => format!("duration[{}]", unit_text(*unit)),
        DataType::Timestamp(unit, None) => format!("timestamp[{}]", unit_text(*unit)),
        DataType::Timestamp(unit, Some(zone)) => {
            format!("timestamp[{}, {zone}]", unit_text(*unit))
        }
        DataType::Interval(unit) => {
            let unit = match unit {
                IntervalUnit::YearMonth => "year_month",
                IntervalUnit::DayTime => "day_time",
                IntervalUnit::MonthDayNano => "month_day_nano",
            };
            format!("interval[{unit}]")
        }
        DataType::List(element) => format!("list<{}>", format(element.data_type())),
        DataType::LargeList(element) => format!("large_list<{}>", format(element.data_type())),
        DataType::FixedSizeList(element, size) => {
            format!("fixed_size_list<{}>({size})", format(element.data_type()))
        }
        DataType::Struct(fields) => format!("struct<{}>", fields_text(fields.iter())),
        DataType::Union(fields, _) => {
            format!(
                "union<{}>",
                fields_text(fields.iter().map(|(_, field)| field))
            )
        }
        DataType::Dictionary(index, value) => {
            format!("dictionary<{}, {}>", format(index), format(value))
        }
        DataType::Map(entries, _) => match map_parts(entries) {
            Some((key, value)) => format!(
                "map<{}, {}>",
                format(key.data_type()),
                format(value.data_type())
            ),
            None => data_type.to_string(),
        },
        // The source language does not have these.
        DataType::BinaryView
        | DataType::Utf8View
        | DataType::ListView(_)
        | DataType::LargeListView(_)
        | DataType::Decimal32(..)
        | DataType::Decimal64(..)
        | DataType::RunEndEncoded(..) => data_type.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_a_type_reads_back_as_the_same_type() {
        // Arrange
        let texts = [
            "null",
            "bool",
            "float16",
            "large_utf8",
            "fixed_size_binary(16)",
            "decimal128(10, 2)",
            "decimal256(40, 0)",
            "time32[ms]",
            "time64[ns]",
            "timestamp[us]",
            "timestamp[ns, America/New_York]",
            "timestamp[s, +02:00]",
            "duration[s]",
            "interval[month_day_nano]",
            "large_list<list<int8>>",
            "fixed_size_list<float32>(3)",
            "map<utf8, list<int32>>",
            "dictionary<int16, utf8>",
            "struct<a: int32, b: struct<c: utf8>>",
            "union<a: int32, b: map<utf8, bool>>",
        ];

        // Act
        let round_trip = texts.map(|text| parse(text).map(|data_type| format(&data_type)));

        // Assert
        assert_eq!(round_trip, texts.map(|text| Ok(text.to_string())));
    }

    #[test]
    fn wrong_types_are_rejected() {
        // Arrange
        let texts = [
            "",
            "int33",
            "list",
            "list<>",
            "list<int32",
            "list<int32>>",
            "map<utf8>",
            "map<null, int32>",
            "struct<>",
            "struct<a: int32, a: utf8>",
            "time32[ns]",
            "time64[s]",
            "decimal128(39, 2)",
            "decimal128(10, 11)",
            "fixed_size_binary(0)",
            "fixed_size_list<int8>(-1)",
            "dictionary<utf8, utf8>",
            "timestamp[us, ]",
        ];

        // Act
        let accepted: Vec<_> = texts.iter().filter(|text| parse(text).is_ok()).collect();

        // Assert
        assert_eq!(accepted, Vec::<&&str>::new());
    }

    #[test]
    fn nesting_has_a_limit() {
        // Arrange
        let text = format!("{}int8{}", "list<".repeat(100_000), ">".repeat(100_000));

        // Act
        let result = parse(&text);

        // Assert
        assert!(result.is_err());
    }
}
