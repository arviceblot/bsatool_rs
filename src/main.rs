use std::fs;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::{Parser, Subcommand};
use indicatif::ProgressBar;
use tabled::builder::Builder;
use tabled::settings::Style;

use bsatoollib as bsa;

#[derive(Parser)]
#[command(author, version, about)]
struct Cli {
    /// BSA file to use
    file: String,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List the files presents in the given BSA file
    List {
        /// Include extra information in archive listing
        #[arg(short, long, default_value_t = false)]
        long: bool,
    },
    /// Extract a file from the given BSA file
    Extract {
        /// Create directory hierarchy on file extraction
        #[arg(short, long, default_value_t = true)]
        full_path: bool,
        /// Output directory path
        #[arg(short, long, default_value_t = String::from("."), value_hint = clap::ValueHint::DirPath)]
        output: String,
        /// Files to extract from BSA
        #[arg(short, long)]
        extract_files: Vec<String>,
    },
    /// Extract all files from the given BSA file
    ExtractAll {
        /// Output directory path
        #[arg(short, long, default_value_t = String::from("."), value_hint = clap::ValueHint::DirPath)]
        output: String,
    },
    /// Create a new BSA file with given files for archiving
    Create {
        /// Files to add to BSA
        #[arg(last = true)]
        files: Vec<String>,
    },
}

fn open_bsa(filename: &str) -> Result<bsa::BsaReader<BufReader<File>>> {
    let file = File::open(filename)?;
    Ok(bsa::BsaReader::read_header(BufReader::new(file))?)
}

fn list(bsa: &bsa::BsaReader<BufReader<File>>, long_format: bool) {
    let files = bsa.files();

    if !long_format {
        for file in files {
            println!("{}", file.name)
        }
        return;
    }

    // longformat
    let mut builder = Builder::default();
    builder.set_header(["name", "size", "offset"]);
    for file in files {
        builder.push_record([
            file.name.to_string(),
            file.file_size.to_string(),
            format!("0x{:x}", file.offset),
        ]);
    }
    let mut table = builder.build();
    table.with(Style::modern());
    println!("{}", table);
}

fn extract(
    bsa: &mut bsa::BsaReader<BufReader<File>>,
    full_path: bool,
    out_dir: &str,
    extract_files: &[String],
) -> Result<()> {
    for extract_file in extract_files.iter() {
        let archive_path = extract_file.replace('/', "\\");
        let extract_path = extract_file.replace('\\', "/");

        if !bsa.exists(&archive_path) {
            println!("ERROR: file '{}' not found in BSA!", extract_file);
            continue;
        }

        let rel_path = Path::new(&extract_path);
        let mut target = PathBuf::from(out_dir);
        if full_path {
            target.push(rel_path);
        } else {
            target.push(rel_path.file_name().unwrap());
        }

        // Create the directory hierarchy
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        // Get a buffer for the file to extract
        let data = bsa.get_file_data(&archive_path)?;

        // Write the file to disk
        println!(
            "Extracting {} to {}",
            extract_file,
            target.to_str().unwrap()
        );
        let f = File::create(target)?;
        let mut f = BufWriter::new(f);
        f.write_all(&data)?;
        f.flush()?;
    }
    Ok(())
}

fn extract_all(bsa: &mut bsa::BsaReader<BufReader<File>>, out_dir: &str) -> Result<()> {
    let pb = ProgressBar::new(bsa.len() as u64);

    // Index-based access is needed because reading file data borrows the
    // reader mutably.
    for i in 0..bsa.len() {
        let name = bsa[i].name.clone();
        let data = bsa.get_file_data_by_index(i)?;
        pb.inc(1);

        let extract_path = name.replace('\\', "/");
        let target = Path::new(out_dir).join(extract_path);

        // Create the directory hierarchy
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        // Write the file to disk
        let f = File::create(target)?;
        let mut f = BufWriter::new(f);
        f.write_all(&data)?;
        f.flush()?;
    }
    pb.finish_with_message("done");
    Ok(())
}

fn create(filename: &str, files: &[String]) -> Result<()> {
    let output = BufWriter::new(File::create(filename)?);
    let mut writer = bsa::BsaWriter::new(output);
    for file in files {
        writer.add_file(file)?;
    }
    writer.finish()?;
    Ok(())
}

fn main() -> Result<()> {
    let args = Cli::parse();
    let filename = args.file;

    match &args.command {
        Commands::List { long } => {
            list(&open_bsa(&filename)?, *long);
        }
        Commands::Extract {
            full_path,
            output,
            extract_files,
        } => {
            extract(&mut open_bsa(&filename)?, *full_path, output, extract_files)?;
        }
        Commands::ExtractAll { output } => {
            extract_all(&mut open_bsa(&filename)?, output)?;
        }
        Commands::Create { files } => {
            create(&filename, files)?;
        }
    }

    Ok(())
}
