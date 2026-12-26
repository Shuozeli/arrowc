use arrow_ipc::writer::StreamWriter;
use arrow_schema::{ArrowError, Schema};

/// The schema as an Arrow IPC stream without record batches, which every
/// Arrow library can open.
pub fn write_ipc(schema: &Schema) -> Result<Vec<u8>, ArrowError> {
    let mut content = Vec::new();
    StreamWriter::try_new(&mut content, schema)?.finish()?;
    Ok(content)
}
