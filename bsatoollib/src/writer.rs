//! BSA file writer
use crate::error::{BsaError, BsaResult};
use crate::file_data::BsaFileData;
use crate::MAGIC_HEADER;
use std::{
    fs,
    io::{BufReader, Write},
    path::{Path, PathBuf},
};

/// Where the data for a queued file comes from
#[derive(Debug)]
enum Source {
    /// Read from a file on disk when the archive is written
    Path(PathBuf),
    /// Already held in memory
    Data(Vec<u8>),
}

/// BSA writer
///
/// Queues files with [`BsaWriter::add_file`] or
/// [`BsaWriter::add_file_data`] and writes the archive with
/// [`BsaWriter::finish`].
#[derive(Debug)]
pub struct BsaWriter<W: Write> {
    writer: W,
    files: Vec<BsaFileData>,
    sources: Vec<Source>,
}

impl<W: Write> BsaWriter<W> {
    /// Create a new BSA writer around the given output
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            files: Vec::new(),
            sources: Vec::new(),
        }
    }

    /// Number of files queued for writing
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether no files have been queued
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Queue a file from disk
    ///
    /// The file is read when [`BsaWriter::finish`] is called. The name stored
    /// in the archive is the given path, lowercased with `/` replaced by `\`.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> BsaResult<usize> {
        let path = path.as_ref();
        let size = fs::metadata(path)?.len();
        let name = normalize_name(&path.to_string_lossy());
        self.push(name, size, Source::Path(path.to_path_buf()))
    }

    /// Queue a file from memory
    ///
    /// The name is normalized the same way as for [`BsaWriter::add_file`].
    pub fn add_file_data(&mut self, name: impl Into<String>, data: Vec<u8>) -> BsaResult<usize> {
        let name = normalize_name(&name.into());
        let size = data.len() as u64;
        self.push(name, size, Source::Data(data))
    }

    fn push(&mut self, name: String, size: u64, source: Source) -> BsaResult<usize> {
        if self.files.iter().any(|f| f.name == name) {
            return Err(BsaError::DuplicateFile(name));
        }

        // Offsets stored here are relative to the data section, matching the
        // on-disk format. The reader exposes them as absolute offsets.

        let file_size = u32::try_from(size).map_err(|_| BsaError::FileTooLarge(size))?;
        let offset = match self.files.last() {
            Some(last) => last
                .offset
                .checked_add(last.file_size as u32)
                .ok_or(BsaError::ArchiveTooLarge)?,
            None => 0,
        };

        let index = self.files.len();
        self.files.push(BsaFileData {
            file_size: file_size as usize,
            offset,
            name,
        });
        self.sources.push(source);
        Ok(index)
    }

    /// Write the queued files and return the underlying writer
    pub fn finish(self) -> BsaResult<W> {
        let Self {
            mut writer,
            files,
            sources,
        } = self;

        let filenum = u32::try_from(files.len()).map_err(|_| BsaError::ArchiveTooLarge)?;

        // Magic header
        writer.write_all(MAGIC_HEADER)?;

        // Hash offset: size of the size/offset table plus the string table
        let mut hash_offset = 12u64 * filenum as u64;
        for file in &files {
            hash_offset += file.name.len() as u64 + 1;
        }
        let hash_offset = u32::try_from(hash_offset).map_err(|_| BsaError::ArchiveTooLarge)?;
        writer.write_all(&hash_offset.to_le_bytes())?;
        writer.write_all(&filenum.to_le_bytes())?;

        // File size and data offset records
        for file in &files {
            let file_size = u32::try_from(file.file_size)
                .map_err(|_| BsaError::FileTooLarge(file.file_size as u64))?;
            writer.write_all(&file_size.to_le_bytes())?;
            writer.write_all(&file.offset.to_le_bytes())?;
        }

        // Filename offsets within the string table
        let mut name_offset: u32 = 0;
        for file in &files {
            writer.write_all(&name_offset.to_le_bytes())?;
            name_offset = name_offset
                .checked_add(file.name.len() as u32 + 1)
                .ok_or(BsaError::ArchiveTooLarge)?;
        }

        // String table
        for file in &files {
            writer.write_all(file.name.as_bytes())?;
            writer.write_all(&[0])?;
        }

        // Hash table
        for file in &files {
            let mut terminated = file.name.clone();
            terminated.push('\0');
            writer.write_all(&calculate_hash(&terminated).to_le_bytes())?;
        }

        // File data
        for (file, source) in files.iter().zip(sources) {
            match source {
                Source::Path(path) => {
                    let mut reader = BufReader::new(fs::File::open(&path)?);
                    let written = std::io::copy(&mut reader, &mut writer)?;
                    if written != file.file_size as u64 {
                        return Err(BsaError::BytesWritten {
                            expected: file.file_size as u32,
                            actual: written as usize,
                        });
                    }
                }
                Source::Data(data) => writer.write_all(&data)?,
            }
        }

        writer.flush()?;
        Ok(writer)
    }
}

/// Normalize a file name for storage in a BSA
fn normalize_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('/', "\\")
}

/// Calculate the BSA hash for a file name
fn calculate_hash(name: &str) -> u64 {
    let lower_name = name.to_ascii_lowercase();
    let characters: Vec<char> = lower_name.chars().collect();
    let l = characters.len() as u32 >> 1;

    let (mut sum, mut off): (u32, u32) = (0, 0);
    for (i, c) in characters.iter().enumerate() {
        if i as u32 >= l {
            break;
        }
        sum ^= (*c as u32) << (off & 0x1F);
        off += 8;
    }
    let low = sum;

    let mut sum: u64 = 0;
    off = 0;
    for c in characters.iter() {
        let temp = (*c as u32) << (off & 0x1F);
        sum ^= temp as u64;
        let n = temp & 0x1F;
        sum = (sum << (32 - n)) | (sum >> n); // binary "rotate right"
        off += 8;
    }

    (low as u64) | (sum << 32)
}
