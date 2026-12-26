use super::*;
use crate::parse;

fn generate(yaml: &str) -> Result<String, UnsupportedType> {
    generate_rust(&parse(yaml.as_bytes()).expect("the schema is valid"))
}

fn one_column(data_type: &str) -> String {
    format!(
        "version: 1\nschemas:\n  - name: shop.Order\n    fields:\n      - {{name: v, type: '{data_type}'}}\n"
    )
}

#[test]
fn dots_in_a_schema_name_become_modules() {
    // Arrange
    let yaml = one_column("int32");

    // Act
    let code = generate(&yaml).expect("int32 is supported");

    // Assert
    assert!(code.contains("pub mod shop {\n    /// A row of the schema `shop.Order`."));
}

#[test]
fn a_dictionary_of_maps_is_rejected_with_its_place() {
    // Arrange
    let yaml = one_column("list<dictionary<int32, map<utf8, int32>>>");

    // Act
    let error = generate(&yaml).expect_err("maps cannot be compared");

    // Assert
    assert_eq!(
        error.to_string(),
        "'shop.Order.v.item': no Rust code for 'dictionary<int32, map<utf8, int32>>': \
         the values cannot be compared"
    );
}

#[test]
fn code_for_a_plain_schema_has_only_the_functions_it_calls() {
    // Arrange
    let yaml = one_column("int32");

    // Act
    let code = generate(&yaml).expect("int32 is supported");

    // Assert
    assert!(code.contains("fn column<"));
    assert!(!code.contains("fn dictionary<"));
}

#[test]
fn the_name_of_the_rust_file_can_be_a_module() {
    // Arrange
    let path = Path::new("schemas/user-events.v1.yaml");

    // Act
    let name = file_name(path);

    // Assert
    assert_eq!(name.as_deref(), Some("user_events_v1.rs"));
}
