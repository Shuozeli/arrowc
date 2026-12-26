//! Runs the compiler in a Cargo build script.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::{file_name, generate_rust, parse, ParseError, UnsupportedType};

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("{}: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{}: {source}", .path.display())]
    Parse { path: PathBuf, source: ParseError },
    #[error("{}: {source}", .path.display())]
    Unsupported {
        path: PathBuf,
        source: UnsupportedType,
    },
    #[error("{}: the name has no usable stem", .0.display())]
    FileName(PathBuf),
    #[error("two schema files would both write {0}")]
    DuplicateOutput(String),
}

/// Writes one Rust file for every schema file into `out_dir`, the value of
/// `OUT_DIR` in a build script, and tells Cargo to watch the schema files.
/// `schemas/orders.yaml` becomes `orders.rs`.
pub fn compile<P: AsRef<Path>>(files: &[P], out_dir: &Path) -> Result<(), BuildError> {
    let mut outputs = BTreeSet::new();
    for path in files.iter().map(AsRef::as_ref) {
        println!("cargo:rerun-if-changed={}", path.display());
        let output = file_name(path).ok_or_else(|| BuildError::FileName(path.to_path_buf()))?;
        if !outputs.insert(output.clone()) {
            return Err(BuildError::DuplicateOutput(output));
        }
        let content = fs::read(path).map_err(|source| BuildError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let schemas = parse(&content).map_err(|source| BuildError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        let code = generate_rust(&schemas).map_err(|source| BuildError::Unsupported {
            path: path.to_path_buf(),
            source,
        })?;
        let output = out_dir.join(output);
        fs::write(&output, code).map_err(|source| BuildError::Io {
            path: output,
            source,
        })?;
    }
    Ok(())
}
