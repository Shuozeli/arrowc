//! Writes a schema with every type and many ways to nest them, and compiles
//! it with the schemas in `schemas/`.

use std::env;
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;

const LEAVES: &[&str] = &[
    "null",
    "bool",
    "int8",
    "int16",
    "int32",
    "int64",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "float16",
    "float32",
    "float64",
    "utf8",
    "large_utf8",
    "binary",
    "large_binary",
    "fixed_size_binary(3)",
    "date32",
    "date64",
    "time32[s]",
    "time32[ms]",
    "time64[us]",
    "time64[ns]",
    "timestamp[s]",
    "timestamp[ms, UTC]",
    "timestamp[us, America/New_York]",
    "timestamp[ns]",
    "duration[s]",
    "duration[ms]",
    "duration[us]",
    "duration[ns]",
    "interval[year_month]",
    "interval[day_time]",
    "interval[month_day_nano]",
    "decimal128(10, 2)",
    "decimal256(40, 5)",
];

const KEYS: &[&str] = &[
    "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64",
];

/// Whether values of the type can be without nulls. A union is null when its
/// member is.
fn can_be_required(data_type: &str) -> bool {
    data_type != "null" && !(data_type.starts_with("union<") && data_type.contains("null"))
}

/// Every way to put a type into another one.
fn around(inner: &str) -> Vec<String> {
    let mut types = vec![
        format!("list<{inner}>"),
        format!("large_list<{inner}>"),
        format!("fixed_size_list<{inner}>(2)"),
        format!("map<int32, {inner}>"),
        format!("struct<x: {inner}>"),
        format!("struct<x: {inner}, y: utf8>"),
        format!("union<x: {inner}>"),
        format!("union<x: int32, y: {inner}>"),
    ];
    if can_be_required(inner) {
        types.push(format!("map<{inner}, utf8>"));
    }
    let comparable = !["null", "map", "union"]
        .iter()
        .any(|name| inner.contains(name));
    // `arrow` cannot compare the values of a dictionary of such a dictionary.
    let comparable = comparable && !inner.starts_with("dictionary");
    if comparable {
        types.push(format!("dictionary<int32, {inner}>"));
    }
    types
}

fn types() -> Vec<String> {
    let mut types: Vec<String> = LEAVES.iter().map(|leaf| leaf.to_string()).collect();
    types.extend(KEYS.iter().map(|key| format!("dictionary<{key}, utf8>")));
    types.extend(LEAVES.iter().flat_map(|leaf| around(leaf)));
    // Every kind of nesting in every other, and a part of those one deeper.
    for leaf in ["int32", "null"] {
        for one in around(leaf) {
            types.extend(around(&one));
        }
    }
    let deeper: Vec<_> = around("utf8")
        .iter()
        .flat_map(|one| around(one))
        .flat_map(|two| around(&two))
        .step_by(7)
        .collect();
    types.extend(deeper);
    types
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var("OUT_DIR")?);

    let mut yaml = "version: 1\nschemas:\n".to_string();
    let mut list = "pub const CASES: &[Case] = &[\n".to_string();
    for (index, data_type) in types().iter().enumerate() {
        write!(
            yaml,
            "  - name: T{index}\n    fields:\n      - {{name: v, type: '{data_type}'}}\n"
        )?;
        writeln!(list, "    case!(T{index}, {data_type:?}),")?;
        if can_be_required(data_type) {
            yaml.push_str(&format!(
                "      - {{name: r, type: '{data_type}', nullable: false}}\n"
            ));
        }
    }
    // Required columns below a null struct.
    yaml.push_str(
        "  - name: RequiredInStruct
    fields:
      - name: v
        type:
          struct:
            - {name: a, type: int32, nullable: false}
            - {name: b, type: utf8, nullable: false}
            - {name: c, type: 'fixed_size_list<int32>(2)', nullable: false}
            - {name: d, type: 'union<x: int32, y: utf8>', nullable: false}
            - {name: e, type: 'map<utf8, int32>', nullable: false}
            - name: f
              nullable: false
              type:
                struct:
                  - {name: g, type: 'dictionary<int8, utf8>', nullable: false}
",
    );
    list.push_str("    case!(RequiredInStruct, \"required columns in a struct\"),\n];\n");
    let all_types = out.join("all_types.yaml");
    fs::write(&all_types, yaml)?;
    fs::write(out.join("cases.rs"), list)?;

    let files = [
        all_types,
        "schemas/ecommerce.yaml".into(),
        "schemas/names.yaml".into(),
    ];
    arrowc_rs_compiler::cargo_build::compile(&files, &out)?;
    Ok(())
}
