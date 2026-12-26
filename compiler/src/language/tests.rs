use super::*;

fn problems(yaml: &str) -> Vec<String> {
    match parse(yaml.as_bytes()) {
        Ok(_) => Vec::new(),
        Err(error) => error.problems.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn reads_names_nullability_and_metadata() {
    // Arrange
    let yaml = "
version: 1
schemas:
  - name: shop.Order
    metadata: {owner: sales}
    fields:
      - {name: id, type: int64, nullable: false, metadata: {unit: none}}
      - name: address
        type:
          struct:
            - {name: city, type: utf8}
";

    // Act
    let schemas = parse(yaml.as_bytes()).expect("the file is valid");

    // Assert
    let city = Field::new("city", DataType::Utf8, true);
    let expected = Schema::new_with_metadata(
        vec![
            Field::new("id", DataType::Int64, false)
                .with_metadata(HashMap::from([("unit".to_string(), "none".to_string())])),
            Field::new("address", DataType::Struct(vec![city].into()), true),
        ],
        HashMap::from([("owner".to_string(), "sales".to_string())]),
    );
    assert_eq!(
        schemas,
        [NamedSchema {
            name: "shop.Order".to_string(),
            schema: expected
        }]
    );
}

#[test]
fn reads_json() {
    // Arrange
    let json = "{\n\t\"version\": 1,\n\t\"schemas\": [\n\t\t{\"name\": \"A\", \"fields\": \
                [{\"name\": \"x\", \"type\": \"int8\"}]}\n\t]\n}\n";

    // Act
    let schemas = parse(json.as_bytes()).expect("the file is valid");

    // Assert
    assert_eq!(schemas[0].schema.field(0).data_type(), &DataType::Int8);
}

#[test]
fn reports_all_problems_of_a_file() {
    // Arrange
    let yaml = "
version: 2
schemas:
  - {name: 1st, fields: []}
  - {name: A, fields: [{name: x, type: int33}, {name: '', type: int8}, {name: n, type: 'null', nullable: false}]}
  - {name: A, fields: []}
";

    // Act
    let problems = problems(yaml);

    // Assert
    assert_eq!(
        problems,
        [
            "unsupported version 2; the only version is 1",
            "invalid schema name '1st'; use letters, digits and '_', with '.' between parts",
            "field 'A.x': unknown type 'int33'",
            "'A' has a field without a name",
            "field 'A.n': a null column must be nullable",
            "duplicate schema 'A'",
        ]
    );
}

#[test]
fn an_unknown_key_is_reported_with_its_line() {
    // Arrange
    let yaml =
        "version: 1\nschemas:\n  - name: A\n    fields:\n      - name: x\n        type: int8\n        nulable: false\n";

    // Act
    let problems = problems(yaml);

    // Assert
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("7:9: "), "{}", problems[0]);
    assert!(problems[0].contains("unknown field `nulable`"));
}

#[test]
fn a_problem_inside_of_a_struct_is_reported_at_its_place() {
    // Arrange
    let yaml = "
version: 1
schemas:
  - name: A
    fields:
      - name: x
        type:
          struct:
            - {name: y, typ: int8}
";

    // Act
    let problems = problems(yaml);

    // Assert
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("9:"), "{}", problems[0]);
    assert!(
        problems[0].contains("unknown field `typ`"),
        "{}",
        problems[0]
    );
}
