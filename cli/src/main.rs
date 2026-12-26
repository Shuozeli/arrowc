use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use arrowc_rs_compiler::{file_name, generate_rust, parse, write_ipc, NamedSchema};
use clap::{ArgGroup, Parser};

/// Compiles Apache Arrow schemas written in YAML or JSON.
#[derive(Parser)]
#[command(name = "arrowc", version)]
#[command(group = ArgGroup::new("output").required(true).multiple(true))]
struct Arguments {
    /// Write a Rust file for every schema file.
    #[arg(long, group = "output")]
    rust: bool,

    /// Write an Arrow IPC stream without rows for every schema, as
    /// <FILE STEM>/<SCHEMA NAME>.arrows.
    #[arg(long, group = "output")]
    ipc: bool,

    /// Only check the schema files.
    #[arg(long, group = "output", conflicts_with_all = ["rust", "ipc"])]
    check: bool,

    /// The directory for the output.
    #[arg(short, long, value_name = "DIR", required_unless_present = "check")]
    out: Option<PathBuf>,

    /// The schema files.
    #[arg(required = true, value_name = "FILE")]
    files: Vec<PathBuf>,
}

struct Output {
    path: PathBuf,
    content: Vec<u8>,
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            ExitCode::FAILURE
        }
    }
}

/// Compiles all files and writes only if all of them are correct.
fn run(arguments: &Arguments) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let mut outputs = Vec::new();
    for file in &arguments.files {
        match compile(arguments, file) {
            Ok(compiled) => outputs.extend(compiled),
            Err(found) => problems.extend(
                found
                    .into_iter()
                    .map(|problem| format!("{}:{problem}", file.display())),
            ),
        }
    }
    let mut paths = BTreeSet::new();
    for output in &outputs {
        if !paths.insert(&output.path) {
            problems.push(format!(
                "two schema files would both write {}",
                output.path.display()
            ));
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let Some(directory) = &arguments.out else {
        return Ok(());
    };
    for output in outputs {
        let path = directory.join(output.path);
        write(&path, &output.content)
            .map_err(|error| vec![format!("{}: {error}", path.display())])?;
    }
    Ok(())
}

fn compile(arguments: &Arguments, file: &Path) -> Result<Vec<Output>, Vec<String>> {
    let one = |problem: String| vec![format!(" {problem}")];
    let content = fs::read(file).map_err(|error| one(error.to_string()))?;
    let schemas = parse(&content).map_err(|error| {
        error
            .problems
            .iter()
            .map(|problem| match problem.location {
                Some(_) => problem.to_string(),
                None => format!(" {problem}"),
            })
            .collect::<Vec<_>>()
    })?;
    let mut outputs = Vec::new();
    if arguments.rust {
        outputs.push(Output {
            path: file_name(file)
                .ok_or_else(|| one("the name has no usable stem".to_string()))?
                .into(),
            content: generate_rust(&schemas)
                .map_err(|error| one(error.to_string()))?
                .into_bytes(),
        });
    }
    if arguments.ipc {
        let stem = file
            .file_stem()
            .ok_or_else(|| one("the name has no stem".to_string()))?;
        for NamedSchema { name, schema } in &schemas {
            outputs.push(Output {
                path: Path::new(stem).join(format!("{name}.arrows")),
                content: write_ipc(schema)
                    .map_err(|error| one(format!("schema '{name}': {error}")))?,
            });
        }
    }
    Ok(outputs)
}

fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::write(path, content)
}
