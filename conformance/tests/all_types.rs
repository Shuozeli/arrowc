//! Random Arrow data for every type goes through the generated rows and must
//! come back equal.

use arrow::array::{new_empty_array, new_null_array, Array, RecordBatch};
use arrow::datatypes::SchemaRef;
use arrowc_conformance::all_types::RequiredInStruct;
use arrowc_conformance::cases::CASES;
use arrowc_conformance::random::random_batch;
use rand::rngs::StdRng;
use rand::SeedableRng;

/// What does not come back equal, for every type.
fn failures(batches: impl Fn(&mut StdRng, &SchemaRef) -> RecordBatch) -> Vec<String> {
    let mut random = StdRng::seed_from_u64(7);
    let mut failures = Vec::new();
    for case in CASES {
        let batch = batches(&mut random, &(case.schema)());
        match (case.round_trip)(&batch) {
            Err(error) => failures.push(format!("{}: {error}", case.data_type)),
            Ok((_, false)) => failures.push(format!("{}: different rows", case.data_type)),
            Ok((written, true)) if written != batch => failures.push(format!(
                "{}: different batches\n{batch:?}\n{written:?}",
                case.data_type
            )),
            Ok(_) => {}
        }
    }
    failures
}

#[test]
fn random_batches_come_back_equal() {
    // Arrange
    let batches = |random: &mut StdRng, schema: &SchemaRef| random_batch(random, schema, 40);

    // Act
    let failures = failures(batches);

    // Assert
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn slices_of_batches_come_back_equal() {
    // Arrange
    let batches =
        |random: &mut StdRng, schema: &SchemaRef| random_batch(random, schema, 40).slice(7, 20);

    // Act
    let failures = failures(batches);

    // Assert
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn empty_batches_come_back_equal() {
    // Arrange
    let batches = |_: &mut StdRng, schema: &SchemaRef| {
        let columns = schema
            .fields()
            .iter()
            .map(|field| new_empty_array(field.data_type()));
        RecordBatch::try_new(schema.clone(), columns.collect()).expect("a valid batch")
    };

    // Act
    let failures = failures(batches);

    // Assert
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn null_structs_hide_what_is_in_their_required_columns() {
    // Arrange
    let schema = RequiredInStruct::schema();
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![new_null_array(schema.field(0).data_type(), 3)],
    )
    .expect("a valid batch");

    // Act
    let rows = RequiredInStruct::from_record_batch(&batch).expect("only the structs are null");

    // Assert
    assert_eq!(rows, vec![RequiredInStruct { v: None }; 3]);
    let written = RequiredInStruct::to_record_batch(&rows).expect("null structs are allowed");
    assert_eq!(written.column(0).null_count(), 3);
}
