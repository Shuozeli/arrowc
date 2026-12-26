//! Compiles Apache Arrow schemas written in YAML into Rust code and Arrow IPC
//! schemas.
//!
//! ```
//! let schemas = arrowc_rs_compiler::parse(
//!     b"
//! version: 1
//! schemas:
//!   - name: shop.Order
//!     fields:
//!       - { name: id, type: int64, nullable: false }
//!       - { name: tags, type: list<utf8> }
//! ",
//! )?;
//! assert_eq!(schemas[0].name, "shop.Order");
//!
//! let code = arrowc_rs_compiler::generate_rust(&schemas)?;
//! assert!(code.contains("pub struct Order"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A build script calls [`cargo_build::compile`] instead.

pub mod cargo_build;
mod ipc;
mod language;
mod rust;
mod type_text;

pub use ipc::write_ipc;
pub use language::{parse, NamedSchema, ParseError, Problem};
pub use rust::{file_name, generate_rust, UnsupportedType};
pub use type_text::{format as format_type, parse as parse_type};
