//! Turns names of the schema language into Rust identifiers.

use std::collections::BTreeSet;

use heck::{ToSnakeCase, ToUpperCamelCase};
use proc_macro2::{Ident, Span};

/// Names that the generated code uses without a path. An item with such a
/// name would hide them.
const USED_BY_GENERATED_CODE: &[&str] = &[
    "Box", "Err", "None", "Ok", "Option", "Result", "Some", "String", "Vec", "bool", "f32", "f64",
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "i128", "usize",
];

/// The names of one scope. Every name is given out once.
#[derive(Default)]
pub struct Names {
    taken: BTreeSet<String>,
}

impl Names {
    /// Names of the items of a module.
    pub fn for_module() -> Self {
        Self {
            taken: USED_BY_GENERATED_CODE
                .iter()
                .map(|name| name.to_string())
                .collect(),
        }
    }

    /// The type `prefix` + `name` and its companion type for the columns.
    pub fn record(&mut self, prefix: &str, name: &str) -> (Ident, Ident) {
        let base = valid(&format!("{prefix}{}", name.to_upper_camel_case()));
        let columns = |record: &str| format!("{record}Columns");
        let record = self.free(&base, |names, candidate| {
            names.is_free(candidate) && names.is_free(&columns(candidate))
        });
        let columns = columns(&record);
        self.taken.insert(record.clone());
        self.taken.insert(columns.clone());
        (identifier(&record), identifier(&columns))
    }

    /// A single type or enum variant.
    pub fn camel(&mut self, prefix: &str, name: &str) -> Ident {
        self.take(&valid(&format!("{prefix}{}", name.to_upper_camel_case())))
    }

    /// A struct field or module.
    pub fn snake(&mut self, name: &str) -> Ident {
        self.take(&valid(&name.to_snake_case()))
    }

    fn take(&mut self, base: &str) -> Ident {
        let name = self.free(base, Self::is_free);
        self.taken.insert(name.clone());
        identifier(&name)
    }

    fn is_free(&self, name: &str) -> bool {
        !self.taken.contains(name)
    }

    /// `base`, or else `base` with the first number from 2 that makes it free.
    fn free(&self, base: &str, is_free: impl Fn(&Self, &str) -> bool) -> String {
        if is_free(self, base) {
            return base.to_string();
        }
        (2_u64..)
            .map(|number| format!("{base}{number}"))
            .find(|candidate| is_free(self, candidate))
            .expect("fewer than 2^64 names are taken")
    }
}

/// `name` with everything replaced that cannot be part of an identifier.
fn valid(name: &str) -> String {
    let mut valid: String = name
        .chars()
        .map(|character| {
            if unicode_ident::is_xid_continue(character) {
                character
            } else {
                '_'
            }
        })
        .collect();
    if !valid.starts_with(unicode_ident::is_xid_start) {
        valid.insert(0, '_');
    }
    // These cannot be raw identifiers.
    if matches!(valid.as_str(), "_" | "self" | "Self" | "super" | "crate") {
        valid.push('_');
    }
    valid
}

fn identifier(name: &str) -> Ident {
    // `gen` is a keyword from the 2024 edition on.
    if name == "gen" || syn::parse_str::<Ident>(name).is_err() {
        Ident::new_raw(name, Span::call_site())
    } else {
        Ident::new(name, Span::call_site())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_names_become_unique_snake_case_identifiers() {
        // Arrange
        let mut names = Names::default();
        let columns = [
            "userId", "user_id", "user id", "type", "gen", "self", "1st", "€", "", "größe", "单价",
        ];

        // Act
        let fields = columns.map(|column| names.snake(column).to_string());

        // Assert
        assert_eq!(
            fields,
            [
                "user_id", "user_id2", "user_id3", "r#type", "r#gen", "self_", "_1st", "__", "__2",
                "größe", "单价",
            ]
        );
    }

    #[test]
    fn a_record_gets_a_name_whose_columns_type_is_free_too() {
        // Arrange
        let mut names = Names::for_module();
        names.record("", "OrderColumns");

        // Act
        let (record, columns) = names.record("", "Order");

        // Assert
        assert_eq!(
            (record.to_string(), columns.to_string()),
            ("Order2".to_string(), "Order2Columns".to_string())
        );
    }

    #[test]
    fn a_type_does_not_hide_a_type_that_the_code_uses() {
        // Arrange
        let mut names = Names::for_module();

        // Act
        let (record, _) = names.record("", "Option");

        // Assert
        assert_eq!(record.to_string(), "Option2");
    }
}
