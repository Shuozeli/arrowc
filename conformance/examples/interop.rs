//! The Rust side of `interop/check.py`.
//!
//! `interop write DIR` writes generated rows as Arrow IPC files. `interop read
//! DIR` checks that the files which other libraries wrote have the same rows.

use std::error::Error;
use std::fs::File;
use std::path::Path;

use arrow::array::RecordBatch;
use arrow::ipc::reader::StreamReader;
use arrow::ipc::writer::StreamWriter;
use arrowc_conformance::cases::CASES;
use arrowc_conformance::ecommerce::{
    Product, ProductDimensions, Sale, SaleItems, SaleShippingAddress,
};
use arrowc_conformance::random::random_batch;
use rand::rngs::StdRng;
use rand::SeedableRng;

fn text(text: &str) -> Option<String> {
    Some(text.to_string())
}

fn products() -> Vec<Product> {
    let dimensions = |length_cm, width_cm, height_cm| {
        Some(ProductDimensions {
            length_cm: Some(length_cm),
            width_cm: Some(width_cm),
            height_cm: Some(height_cm),
        })
    };
    vec![
        Product {
            id: 1,
            name: "Laptop Pro 15".to_string(),
            price: Some(129_999),
            in_stock: Some(true),
            weight_kg: Some(1.8),
            created_at: Some(1_705_314_600_000_000),
            tags: Some(vec![text("electronics"), text("computer")]),
            dimensions: dimensions(40.0, 25.0, 2.0),
        },
        Product {
            id: 2,
            name: "Cloud Storage Plan".to_string(),
            price: Some(999),
            in_stock: Some(true),
            weight_kg: None,
            created_at: Some(1_708_437_600_000_000),
            tags: Some(vec![text("digital"), None]),
            dimensions: None,
        },
        Product {
            id: 3,
            name: "单价 \u{1F4BB}".to_string(),
            price: None,
            in_stock: Some(false),
            weight_kg: Some(2.5),
            created_at: None,
            tags: Some(Vec::new()),
            dimensions: dimensions(30.0, 30.0, 30.0),
        },
        Product {
            id: 4,
            name: String::new(),
            price: Some(-1),
            in_stock: None,
            weight_kg: None,
            created_at: None,
            tags: None,
            dimensions: None,
        },
    ]
}

fn sales() -> Vec<Sale> {
    let item = |product_id, quantity, unit_price| {
        Some(SaleItems {
            product_id: Some(product_id),
            quantity: Some(quantity),
            unit_price: Some(unit_price),
        })
    };
    vec![
        Sale {
            sale_id: 1,
            customer_name: "Alice".to_string(),
            sale_date: Some(19_875),
            items: Some(vec![item(1, 1, 1299.99), item(5, 2, 29.99)]),
            shipping_address: Some(SaleShippingAddress {
                street: text("123 Main St"),
                city: text("Portland"),
                state: text("OR"),
                zip: text("97201"),
            }),
            total_amount: Some(135_997),
            notes: text("Priority shipping"),
        },
        Sale {
            sale_id: 2,
            customer_name: "Bob".to_string(),
            sale_date: Some(19_905),
            items: Some(vec![item(2, 1, 9.99), item(3, 2, 12.5), item(5, 1, 29.99)]),
            shipping_address: None,
            total_amount: Some(6_498),
            notes: None,
        },
    ]
}

fn write(path: &Path, batch: &RecordBatch) -> Result<(), Box<dyn Error>> {
    let mut writer = StreamWriter::try_new(File::create(path)?, &batch.schema())?;
    writer.write(batch)?;
    writer.finish()?;
    Ok(())
}

fn read<T>(
    path: &Path,
    rows: fn(&RecordBatch) -> Result<Vec<T>, arrow::error::ArrowError>,
) -> Result<Vec<T>, Box<dyn Error>> {
    let mut all = Vec::new();
    for batch in StreamReader::try_new(File::open(path)?, None)? {
        all.extend(rows(&batch?)?);
    }
    Ok(all)
}

fn write_all(directory: &Path) -> Result<(), Box<dyn Error>> {
    write(
        &directory.join("products.arrows"),
        &Product::to_record_batch(&products())?,
    )?;
    write(
        &directory.join("sales.arrows"),
        &Sale::to_record_batch(&sales())?,
    )?;
    let mut random = StdRng::seed_from_u64(11);
    for (index, case) in CASES.iter().enumerate() {
        let batch = random_batch(&mut random, &(case.schema)(), 20);
        let (written, _) = (case.round_trip)(&batch)?;
        write(&directory.join(format!("{index}.random.arrows")), &batch)?;
        write(&directory.join(format!("{index}.written.arrows")), &written)?;
    }
    Ok(())
}

fn read_all(directory: &Path) -> Result<(), Box<dyn Error>> {
    for library in ["pyarrow", "duckdb"] {
        let file = |name: &str| directory.join(format!("{name}.{library}.arrows"));
        if read(&file("products"), Product::from_record_batch)? != products() {
            return Err(format!("{library} wrote other products").into());
        }
        if read(&file("sales"), Sale::from_record_batch)? != sales() {
            return Err(format!("{library} wrote other sales").into());
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["write", directory] => write_all(Path::new(directory)),
        ["read", directory] => read_all(Path::new(directory)),
        _ => Err("usage: interop write|read DIR".into()),
    }
}
