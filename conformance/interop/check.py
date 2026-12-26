"""Checks generated code against pyarrow and DuckDB.

Run with the path of the compiled example `interop`:

    uv run --with pyarrow --with pandas --with duckdb conformance/interop/check.py target/release/examples/interop
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq


def read(path):
    with pa.ipc.open_stream(path) as reader:
        table = reader.read_all()
    table.validate(full=True)
    return table


def write(path, table):
    with pa.ipc.new_stream(path, table.schema) as writer:
        writer.write_table(table)


def check_all_types(directory):
    count = 0
    unreadable = []
    for path in sorted(directory.glob("*.random.arrows")):
        random = read(path)
        written = read(path.with_name(path.name.replace("random", "written")))
        assert random.schema.equals(written.schema, check_metadata=True), path
        for name in random.schema.names:
            data_type = random.schema.field(name).type
            try:
                expected = random.column(name).to_pylist()
            except (pa.ArrowNotImplementedError, OverflowError, ValueError) as error:
                unreadable.append(f"{data_type}: {error}")
                continue
            assert expected == written.column(name).to_pylist(), f"{data_type} differs"
            count += 1
    print(f"pyarrow: {count} columns equal, {len(unreadable)} have no Python values")
    for line in unreadable:
        print(f"  {line}")
    assert count > 0


def check_duckdb(directory, products, sales):
    connection = duckdb.connect()
    connection.execute("SET TimeZone = 'UTC'")
    connection.register("products", products)
    connection.register("sales", sales)

    def one(query):
        return connection.execute(query).fetchone()[0]

    assert one("SELECT count(*) FROM products") == 4
    assert str(one("SELECT sum(price) FROM products")) == "1309.97"
    assert one("SELECT name FROM products WHERE list_contains(tags, 'digital')") == "Cloud Storage Plan"
    assert one("SELECT dimensions.length_cm FROM products WHERE id = 1") == 40.0
    assert one("SELECT count(*) FROM products WHERE dimensions IS NULL") == 2
    assert one("SELECT strftime(created_at, '%Y-%m-%d %H:%M') FROM products WHERE id = 1") == "2024-01-15 10:30"
    assert one("SELECT count(*) FROM (SELECT unnest(items) FROM sales)") == 5
    assert one("SELECT shipping_address.city FROM sales WHERE sale_id = 1") == "Portland"
    assert str(one("SELECT sale_date FROM sales WHERE sale_id = 1")) == "2024-06-01"
    # Through a DuckDB table and a Parquet file.
    for name in ["products", "sales"]:
        parquet = directory / f"{name}.parquet"
        connection.execute(f"CREATE TABLE {name}_copy AS SELECT * FROM {name}")
        connection.execute(f"COPY {name}_copy TO '{parquet}' (FORMAT parquet)")
        table = connection.sql(f"SELECT * FROM '{parquet}'").to_arrow_table()
        write(directory / f"{name}.duckdb.arrows", table)
    print("DuckDB: queries and copies are correct")


def main():
    interop = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as name:
        directory = Path(name)
        subprocess.run([interop, "write", directory], check=True)
        products = read(directory / "products.arrows")
        sales = read(directory / "sales.arrows")
        assert products.column("name").to_pylist()[0] == "Laptop Pro 15"
        for name, table in [("products", products), ("sales", sales)]:
            pq.write_table(table, directory / f"{name}.pyarrow.parquet")
            write(directory / f"{name}.pyarrow.arrows", pq.read_table(directory / f"{name}.pyarrow.parquet"))
        check_duckdb(directory, products, sales)
        check_all_types(directory)
        subprocess.run([interop, "read", directory], check=True)
        print("Rust: the files of pyarrow and DuckDB have the same rows")


main()
