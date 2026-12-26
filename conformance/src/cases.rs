//! Every type of the schema language and what its generated code does.

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;

use crate::all_types::*;

pub struct Case {
    pub data_type: &'static str,
    pub schema: fn() -> SchemaRef,
    /// Batch to rows, rows to batch, and that batch to rows again. Returns the
    /// new batch and whether the rows of both are equal.
    pub round_trip: fn(&RecordBatch) -> Result<(RecordBatch, bool), ArrowError>,
}

macro_rules! case {
    ($row:ident, $data_type:expr) => {
        Case {
            data_type: $data_type,
            schema: $row::schema,
            round_trip: |batch| {
                let rows = $row::from_record_batch(batch)?;
                let written = $row::to_record_batch(&rows)?;
                let again = $row::from_record_batch(&written)?;
                Ok((written, rows == again))
            },
        }
    };
}

include!(concat!(env!("OUT_DIR"), "/cases.rs"));
