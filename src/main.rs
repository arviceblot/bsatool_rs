//! Command line tool for working with Morrowind BSA archives.

use std::collections::HashSet;
use std::fs;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use clap::{ArgAction, Parser, Subcommand, ValueHint};
use indicatif::ProgressBar;
use tabled::builder::Builder;
use tabled::settings::Style;

use bsatoollib as bsa;

type FileReader = bsa::BsaReader<BufReader<File>>;

#[derive(Parser)]
#[command(author, version, about)]
struct Cli {
    /// BSA archive to read, or the archive to create with `create`
    #[arg(value_hint = ValueHint::FilePath)]
    file: PathBuf,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List the files present in the given BSA file
    List {
        /// Include size and offset in the listing
        #[arg(short, long)]
        long: bool,
    },
    /// Extract files from the given BSA file
    Extract {
        /// Recreate the archive directory hierarchy (use --full-path=false to flatten)
        #[arg(
            short,
            long,
            action = ArgAction::Set,
            num_args = 0..=1,
            default_missing_value = "true",
            default_value_t = true
        )]
        full_path: bool,
        /// Output directory path
        #[arg(short, long, value_hint = ValueHint::DirPath, default_value = ".")]
        output: PathBuf,
        /// Files to extract from the BSA (case-insensitive, / or \ accepted)
        #[arg(short, long, required = true)]
        extract_files: Vec<String>,
    },
    /// Extract all files from the given BSA file
    ExtractAll {
        /// Output directory path
        #[arg(short, long, value_hint = ValueHint::DirPath, default_value = ".")]
        output: PathBuf,
        /// Number of extraction workers (0 = one per available CPU)
        #[arg(short = 'j', long, default_value_t = 0)]
        jobs: usize,
    },
    /// Create a new BSA file from the given files
    Create {
        /// Strip this prefix from the stored file names
        #[arg(long, value_hint = ValueHint::DirPath)]
        base_dir: Option<PathBuf>,
        /// Files to add to the BSA
        #[arg(last = true, required = true)]
        files: Vec<PathBuf>,
    },
}

fn open_bsa(path: &Path) -> Result<FileReader> {
    bsa::BsaReader::open(path).with_context(|| format!("failed to open {}", path.display()))
}

fn list(archive: &FileReader, long_format: bool) {
    if !long_format {
        for file in archive.files() {
            println!("{}", file.name_lossy());
        }
        return;
    }

    let mut builder = Builder::default();
    builder.push_record(["name", "size", "offset"]);
    for file in archive.files() {
        builder.push_record([
            file.name_lossy().into_owned(),
            file.file_size.to_string(),
            format!("0x{:08x}", file.offset),
        ]);
    }
    let mut table = builder.build();
    table.with(Style::modern());
    println!("{table}");
}

fn create_output(target: &Path) -> Result<BufWriter<File>> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
    }
    let file =
        File::create(target).with_context(|| format!("failed to create {}", target.display()))?;
    Ok(BufWriter::new(file))
}

fn extract(
    archive: &mut FileReader,
    full_path: bool,
    out_dir: &Path,
    extract_files: &[String],
) -> Result<()> {
    let mut missing = 0;
    for extract_file in extract_files {
        let archive_path = extract_file.replace('/', "\\");
        let extract_path = extract_file.replace('\\', "/");
        let relative = Path::new(&extract_path);

        let mut target = out_dir.to_path_buf();
        if full_path {
            target.push(relative);
        } else if let Some(file_name) = relative.file_name() {
            target.push(file_name);
        } else {
            bail!("cannot extract {extract_file:?}: path has no file name");
        }

        if !archive.exists(&archive_path) {
            eprintln!("error: file '{extract_file}' not found in BSA");
            missing += 1;
            continue;
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }

        println!("Extracting {extract_file} to {}", target.display());
        let mut output = BufWriter::new(File::create(&target)?);
        std::io::copy(&mut archive.get_file_reader(&archive_path)?, &mut output)?;
        output.flush()?;
    }

    if missing > 0 {
        bail!("{missing} requested file(s) not found in BSA");
    }
    Ok(())
}

fn extract_all(archive_path: &Path, out_dir: &Path, jobs: usize) -> Result<()> {
    let mut archive = open_bsa(archive_path)?;

    // Snapshot the metadata and validate every target before writing
    // anything, so a bad entry cannot leave a half-extracted archive.
    let entries: Vec<(Vec<u8>, u32, usize)> = archive
        .files()
        .iter()
        .map(|file| (file.name.clone(), file.offset, file.file_size))
        .collect();
    let targets: Vec<PathBuf> = entries
        .iter()
        .map(|(name, _, _)| safe_archive_path(out_dir, name))
        .collect::<Result<_>>()?;

    // Distinct names can still collide on case-insensitive filesystems.
    let mut seen = HashSet::with_capacity(targets.len());
    for target in &targets {
        if !seen.insert(target) {
            bail!("multiple archive entries map to {}", target.display());
        }
    }

    let workers = worker_count(jobs, entries.len());
    let progress = ProgressBar::new(entries.len() as u64);

    if workers <= 1 {
        for (i, target) in targets.iter().enumerate() {
            write_entry(&mut archive, i, target, &progress)?;
        }
    } else {
        extract_all_parallel(archive_path, &entries, &targets, workers, &progress)?;
    }

    progress.finish_with_message("done");
    Ok(())
}

/// Number of extraction workers to use.
fn worker_count(jobs: usize, entries: usize) -> usize {
    let requested = if jobs == 0 {
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
    } else {
        jobs
    };
    requested.clamp(1, entries.max(1))
}

/// Extract one entry through the archive's own reader (sequential path).
fn write_entry(
    archive: &mut FileReader,
    index: usize,
    target: &Path,
    progress: &ProgressBar,
) -> Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut output = BufWriter::new(File::create(target)?);
    std::io::copy(&mut archive.get_file_reader_by_index(index)?, &mut output)?;
    output.flush()?;
    progress.inc(1);
    Ok(())
}

/// Extract entries from several threads, each with its own archive handle.
fn extract_all_parallel(
    archive_path: &Path,
    entries: &[(Vec<u8>, u32, usize)],
    targets: &[PathBuf],
    workers: usize,
    progress: &ProgressBar,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);

    let results: Vec<Result<()>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let result = (|| -> Result<()> {
                        let mut archive = File::open(archive_path).with_context(|| {
                            format!("failed to open {}", archive_path.display())
                        })?;
                        loop {
                            if failed.load(Ordering::Relaxed) {
                                break;
                            }
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            if index >= entries.len() {
                                break;
                            }
                            let (_, offset, size) = &entries[index];
                            let target = &targets[index];

                            if let Some(parent) = target.parent() {
                                fs::create_dir_all(parent)?;
                            }
                            archive.seek(SeekFrom::Start(u64::from(*offset)))?;
                            let mut output = BufWriter::new(File::create(target)?);
                            let copied =
                                std::io::copy(&mut (&mut archive).take(*size as u64), &mut output)?;
                            output.flush()?;
                            if copied != *size as u64 {
                                bail!(
                                    "expected {} bytes for {}, copied {}",
                                    size,
                                    target.display(),
                                    copied
                                );
                            }
                            progress.inc(1);
                        }
                        Ok(())
                    })();
                    if result.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    result
                })
            })
            .collect();

        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("extraction worker panicked")))
            })
            .collect()
    });

    for result in results {
        result?;
    }
    Ok(())
}

/// Join an archive entry name onto an output directory, refusing absolute
/// paths and `..` components so a malicious archive cannot write outside the
/// output directory.
fn safe_archive_path(out_dir: &Path, archive_name: &[u8]) -> Result<PathBuf> {
    if archive_name
        .first()
        .is_some_and(|&byte| byte == b'\\' || byte == b'/')
    {
        bail!(
            "refusing to extract unsafe path {:?}",
            String::from_utf8_lossy(archive_name)
        );
    }

    let mut target = out_dir.to_path_buf();
    for component in archive_name.split(|&byte| byte == b'\\' || byte == b'/') {
        if component.is_empty() || component == b"." {
            continue;
        }
        if component == b".."
            || component.contains(&b':')
            || component.contains(&0)
            || Path::new(String::from_utf8_lossy(component).as_ref()).is_absolute()
        {
            bail!(
                "refusing to extract unsafe path {:?}",
                String::from_utf8_lossy(archive_name)
            );
        }
        push_os_component(&mut target, component);
    }
    Ok(target)
}

/// Push raw name bytes as a single path component.
fn push_os_component(path: &mut PathBuf, component: &[u8]) {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.push(std::ffi::OsStr::from_bytes(component));
    }
    #[cfg(not(unix))]
    {
        path.push(String::from_utf8_lossy(component).as_ref());
    }
}

/// Raw archive-name bytes for a local path.
fn path_name_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().into_owned().into_bytes()
    }
}

fn create(archive_path: &Path, base_dir: Option<&Path>, files: &[PathBuf]) -> Result<()> {
    let mut writer = bsa::BsaWriter::new(create_output(archive_path)?);
    let progress = ProgressBar::new(files.len() as u64);
    let base_dir = match base_dir {
        Some(base) => Some(
            base.canonicalize()
                .with_context(|| format!("failed to resolve base directory {}", base.display()))?,
        ),
        None => None,
    };

    for file in files {
        let stored_name = match &base_dir {
            Some(base) => {
                let resolved = file
                    .canonicalize()
                    .with_context(|| format!("failed to resolve {}", file.display()))?;
                resolved
                    .strip_prefix(base)
                    .with_context(|| {
                        format!(
                            "{} is not inside base directory {}",
                            file.display(),
                            base.display()
                        )
                    })?
                    .to_path_buf()
            }
            None => file.clone(),
        };
        writer.add_file_as(path_name_bytes(&stored_name), file)?;
        progress.inc(1);
    }

    writer.finish()?;
    progress.finish_with_message("done");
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
        Commands::ExtractAll { output, jobs } => {
            extract_all(&filename, output, *jobs)?;
        }
        Commands::Create { base_dir, files } => {
            create(&filename, base_dir.as_deref(), files)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_archive_path_accepts_nested_names() {
        assert_eq!(
            safe_archive_path(Path::new("/tmp/out"), b"textures\\menu\\a.dds").unwrap(),
            PathBuf::from("/tmp/out/textures/menu/a.dds")
        );
        assert_eq!(
            safe_archive_path(Path::new("/tmp/out"), b"./a//b/").unwrap(),
            PathBuf::from("/tmp/out/a/b")
        );
    }

    #[test]
    fn safe_archive_path_rejects_unsafe_names() {
        for name in [
            b"..\\evil.txt".as_slice(),
            b"a/../../evil.txt",
            b"/etc/passwd",
            b"\\absolute.txt",
            b"C:\\evil.txt",
            b"a\\\0b.txt",
        ] {
            assert!(
                safe_archive_path(Path::new("/tmp/out"), name).is_err(),
                "{name:?}"
            );
        }
    }

    #[test]
    fn worker_count_is_bounded() {
        assert_eq!(worker_count(1, 100), 1);
        assert_eq!(worker_count(8, 3), 3);
        assert_eq!(worker_count(8, 0), 1);
    }
}
