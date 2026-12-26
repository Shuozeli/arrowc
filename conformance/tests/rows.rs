//! What the generated types look like to a user.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, DictionaryArray, Int32Array, Int64Array, Int8Array, RecordBatch, StringArray,
};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use arrowc_conformance::ecommerce::{Product, ProductColumns, ProductDimensions, Sale};
use arrowc_conformance::names;

fn product(id: i64, name: &str) -> Product {
    Product {
        id,
        name: name.to_string(),
        price: None,
        in_stock: None,
        weight_kg: None,
        created_at: None,
        tags: None,
        dimensions: None,
    }
}

#[test]
fn rows_come_back_from_a_batch() {
    // Arrange
    let rows = vec![
        Product {
            price: Some(129_999),
            in_stock: Some(true),
            weight_kg: Some(1.8),
            created_at: Some(1_705_314_600_000_000),
            tags: Some(vec![Some("electronics".to_string()), None]),
            dimensions: Some(ProductDimensions {
                length_cm: Some(40.0),
                width_cm: None,
                height_cm: Some(2.0),
            }),
            ..product(1, "Laptop")
        },
        Product {
            tags: Some(Vec::new()),
            ..product(2, "单价")
        },
        product(3, ""),
    ];

    // Act
    let batch = Product::to_record_batch(&rows).expect("the rows are valid");

    // Assert
    assert_eq!(batch.schema(), Product::schema());
    assert_eq!(
        Product::from_record_batch(&batch).expect("the batch fits"),
        rows
    );
}

#[test]
fn columns_give_the_arrays_without_a_copy() {
    // Arrange
    let batch = Product::to_record_batch(&[product(1, "a"), product(2, "b")]).expect("valid rows");

    // Act
    let columns = ProductColumns::try_new(&batch).expect("the batch fits");

    // Assert
    assert_eq!(columns.id.values(), &[1, 2]);
    assert_eq!(columns.name.value(1), "b");
    assert_eq!(columns.price.null_count(), 2);
}

#[test]
fn a_decimal_with_too_many_digits_is_an_error() {
    // Arrange
    let rows = [Product {
        price: Some(i128::MAX),
        ..product(1, "a")
    }];

    // Act
    let result = Product::to_record_batch(&rows);

    // Assert
    assert!(result.is_err());
}

#[test]
fn a_batch_of_another_schema_is_an_error() {
    // Arrange
    let batch = Product::to_record_batch(&[product(1, "a")]).expect("valid rows");

    // Act
    let error = Sale::from_record_batch(&batch).expect_err("the columns are others");

    // Assert
    assert_eq!(
        error.to_string(),
        "Schema error: column 'Sale.sale_id' is missing"
    );
}

fn values(x: ArrayRef) -> RecordBatch {
    let fields = vec![
        Field::new("extra", DataType::Utf8, true),
        Field::new("x", x.data_type().clone(), true),
    ];
    let extra = Arc::new(StringArray::new_null(x.len()));
    RecordBatch::try_new(Arc::new(Schema::new(fields)), vec![extra, x]).expect("a valid batch")
}

#[test]
fn other_columns_are_ignored() {
    // Arrange
    let batch = values(Arc::new(Int32Array::from(vec![Some(7), None])));

    // Act
    let rows = names::OrderItems::from_record_batch(&batch).expect("the column x fits");

    // Assert
    assert_eq!(
        rows,
        [
            names::OrderItems { x: Some(7) },
            names::OrderItems { x: None }
        ]
    );
}

#[test]
fn a_column_of_another_type_is_an_error() {
    // Arrange
    let batch = values(Arc::new(Int64Array::from(vec![7])));

    // Act
    let error = names::OrderItems::from_record_batch(&batch).expect_err("x is no int32");

    // Assert
    assert_eq!(
        error.to_string(),
        "Schema error: column 'OrderItems.x': expected int32, found Int64"
    );
}

#[test]
fn a_null_in_a_required_column_is_an_error() {
    // Arrange
    let batch = Product::to_record_batch(&[product(1, "a")]).expect("valid rows");
    let mut fields: Vec<Field> = batch
        .schema()
        .fields()
        .iter()
        .map(|f| f.as_ref().clone())
        .collect();
    fields[0] = Field::new("id", DataType::Int64, true);
    let mut columns = batch.columns().to_vec();
    columns[0] = Arc::new(Int64Array::new_null(1));
    let batch =
        RecordBatch::try_new(Arc::new(Schema::new(fields)), columns).expect("a valid batch");

    // Act
    let error = Product::from_record_batch(&batch).expect_err("id is required");

    // Assert
    assert_eq!(
        error.to_string(),
        "Invalid argument error: column 'Product.id' has a null but is not nullable"
    );
}

#[test]
fn a_schema_without_columns_keeps_its_rows() {
    // Arrange
    let rows = vec![names::Empty {}; 3];

    // Act
    let batch = names::Empty::to_record_batch(&rows).expect("no columns are fine");

    // Assert
    assert_eq!(
        names::Empty::from_record_batch(&batch).expect("the batch fits"),
        rows
    );
}

#[test]
fn metadata_is_in_the_schema() {
    // Arrange
    let unit = |schema: &Schema| schema.field(0).metadata().get("unit").cloned();

    // Act
    let schema = names::Order::schema();

    // Assert
    assert_eq!(unit(&schema).as_deref(), Some("pieces"));
    assert_eq!(schema.metadata()["owner"], "sales \"team\"");
}

#[test]
fn types_get_free_names_in_their_module() {
    // Arrange
    let order = names::Order {
        items: Some(vec![Some(names::OrderItems2 { x: Some(1) })]),
        columns: Some(names::OrderColumns2 { x: None }),
        items2: names::OrderItems3::A2(Some("text".to_string())),
    };
    let place = names::shop::eu::OrderPlace {
        name: None,
        codes: Some(vec![(1, Some("one".to_string()))]),
    };
    let nested = names::shop::eu::Order { place: Some(place) };

    // Act
    let batch = names::Order::to_record_batch(std::slice::from_ref(&order)).expect("valid rows");
    let nested_batch =
        names::shop::eu::Order::to_record_batch(std::slice::from_ref(&nested)).expect("valid rows");

    // Assert
    assert_eq!(
        names::Order::from_record_batch(&batch).expect("it fits"),
        [order]
    );
    assert_eq!(
        names::shop::eu::Order::from_record_batch(&nested_batch).expect("it fits"),
        [nested]
    );
}

fn levels(texts: impl Iterator<Item = String>) -> Vec<names::Level> {
    texts
        .map(|text| names::Level { level: Some(text) })
        .collect()
}

#[test]
fn a_dictionary_stores_equal_values_once() {
    // Arrange
    let rows = levels(["low", "high", "low"].map(str::to_string).into_iter());

    // Act
    let batch = names::Level::to_record_batch(&rows).expect("two values fit into int8");

    // Assert
    let columns = names::LevelColumns::try_new(&batch).expect("the batch fits");
    assert_eq!(columns.level.values().len(), 2);
    assert_eq!(columns.level.keys().values(), &[0, 1, 0]);
}

#[test]
fn a_dictionary_with_more_values_than_its_keys_is_an_error() {
    // Arrange
    let rows = levels((0..129).map(|number| number.to_string()));

    // Act
    let result = names::Level::to_record_batch(&rows);

    // Assert
    assert!(matches!(
        result,
        Err(ArrowError::DictionaryKeyOverflowError)
    ));
}

#[test]
fn a_null_among_the_values_of_a_dictionary_is_read_as_a_null() {
    // Arrange
    let texts = StringArray::from(vec![Some("low"), None]);
    let column: ArrayRef = Arc::new(DictionaryArray::new(
        Int8Array::from(vec![0, 1]),
        Arc::new(texts),
    ));
    let batch = RecordBatch::try_new(names::Level::schema(), vec![column]).expect("a valid batch");

    // Act
    let rows = names::Level::from_record_batch(&batch).expect("the batch fits");

    // Assert
    let expected = [Some("low".to_string()), None].map(|level| names::Level { level });
    assert_eq!(rows, expected);
}
