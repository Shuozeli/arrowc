use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const VALID: &str =
    "version: 1\nschemas:\n  - name: shop.Order\n    fields:\n      - {name: id, type: int64}\n";

fn arrowc(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arrowc"))
        .current_dir(directory)
        .args(arguments)
        .output()
        .expect("arrowc runs")
}

fn directory(files: &[(&str, &str)]) -> TempDir {
    let directory = TempDir::new().expect("a temporary directory");
    for (name, content) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        fs::write(path, content).expect("a file");
    }
    directory
}

#[test]
fn writes_rust_and_ipc_files() {
    // Arrange
    let directory = directory(&[("my-orders.yaml", VALID)]);

    // Act
    let output = arrowc(
        directory.path(),
        &["--rust", "--ipc", "--out", "out", "my-orders.yaml"],
    );

    // Assert
    assert!(output.status.success(), "{output:?}");
    assert!(directory.path().join("out/my_orders.rs").is_file());
    let ipc = File::open(directory.path().join("out/my-orders/shop.Order.arrows"))
        .expect("the IPC file exists");
    let reader = arrow_ipc::reader::StreamReader::try_new(ipc, None).expect("a valid stream");
    assert_eq!(reader.schema().field(0).name(), "id");
}

#[test]
fn a_wrong_file_is_reported_and_nothing_is_written() {
    // Arrange
    let wrong = VALID.replace("int64", "int65");
    let directory = directory(&[("good.yaml", VALID), ("bad.yaml", &wrong)]);

    // Act
    let output = arrowc(
        directory.path(),
        &["--rust", "--out", "out", "good.yaml", "bad.yaml"],
    );

    // Assert
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "bad.yaml: field 'shop.Order.id': unknown type 'int65'\n"
    );
    assert!(!directory.path().join("out").exists());
}

#[test]
fn two_files_cannot_write_the_same_output() {
    // Arrange
    let directory = directory(&[("a/orders.yaml", VALID), ("b/orders.yaml", VALID)]);

    // Act
    let output = arrowc(
        directory.path(),
        &["--rust", "--out", "out", "a/orders.yaml", "b/orders.yaml"],
    );

    // Assert
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "two schema files would both write orders.rs\n"
    );
}

#[test]
fn check_needs_no_output_directory() {
    // Arrange
    let directory = directory(&[("orders.yaml", VALID)]);

    // Act
    let output = arrowc(directory.path(), &["--check", "orders.yaml"]);

    // Assert
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn some_output_must_be_chosen() {
    // Arrange
    let directory = directory(&[("orders.yaml", VALID)]);

    // Act
    let output = arrowc(directory.path(), &["--out", "out", "orders.yaml"]);

    // Assert
    assert_eq!(output.status.code(), Some(2));
}
