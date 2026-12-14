//! BSA file writer
use crate::error::{BsaError, BsaResult};
use crate::format::{HASH_SIZE, HEADER_SIZE, MAGIC_HEADER, hash_name, normalize_name};
use std::{
    collections::HashSet,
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

/// A file queued for writing
#[derive(Debug)]
struct Entry {
    /// Normalized name stored in the archive
    name: Vec<u8>,
    /// BSA hash of `name`
    hash: u64,
    /// Size of the file data in bytes
    size: u32,
    /// Where the data comes from
    source: Source,
}

/// BSA writer
///
/// Queues files with [`BsaWriter::add_file`] or
/// [`BsaWriter::add_file_data`] and writes the archive with
/// [`BsaWriter::finish`].
///
/// The directory written by [`BsaWriter::finish`] is sorted by file hash,
/// as required by the format, and file names are ASCII-lowercased with `/`
/// replaced by `\`. Names are byte strings, so non-UTF-8 names round-trip
/// unchanged.
///
/// Each queued file is written exactly once. Identical payloads stored under
/// different names are not deduplicated: retail Morrowind archives likewise
/// store every entry separately, with the data section tiling the entries.
#[derive(Debug)]
pub struct BsaWriter<W: Write> {
    writer: W,
    entries: Vec<Entry>,
    names: HashSet<Vec<u8>>,
}

impl<W: Write> BsaWriter<W> {
    /// Create a new BSA writer around the given output
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            entries: Vec::new(),
            names: HashSet::new(),
        }
    }

    /// Number of files queued for writing
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no files have been queued
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Queue a file from disk
    ///
    /// The file is read when [`BsaWriter::finish`] is called. The name stored
    /// in the archive is the given path, lowercased with `/` replaced by `\`.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> BsaResult<usize> {
        let path = path.as_ref();
        let name = path_name_bytes(path);
        self.add_file_as(name, path)
    }

    /// Queue a file from disk under an explicit archive name
    ///
    /// This is useful to store a file without its local directory prefix. The
    /// name is normalized the same way as for [`BsaWriter::add_file`].
    pub fn add_file_as(
        &mut self,
        name: impl AsRef<[u8]>,
        path: impl AsRef<Path>,
    ) -> BsaResult<usize> {
        let path = path.as_ref();
        let size = fs::metadata(path)?.len();
        self.push(name.as_ref(), size, Source::Path(path.to_path_buf()))
    }

    /// Queue a file from memory
    ///
    /// The name is normalized the same way as for [`BsaWriter::add_file`].
    pub fn add_file_data(&mut self, name: impl AsRef<[u8]>, data: Vec<u8>) -> BsaResult<usize> {
        let size = data.len() as u64;
        self.push(name.as_ref(), size, Source::Data(data))
    }

    fn push(&mut self, name: &[u8], size: u64, source: Source) -> BsaResult<usize> {
        let name = normalize_name(name);
        if !self.names.insert(name.clone()) {
            return Err(BsaError::DuplicateFile(
                String::from_utf8_lossy(&name).into_owned(),
            ));
        }

        let size = u32::try_from(size).map_err(|_| BsaError::FileTooLarge(size))?;
        let hash = hash_name(&name);
        self.entries.push(Entry {
            name,
            hash,
            size,
            source,
        });
        Ok(self.entries.len() - 1)
    }

    /// Write the queued files and return the underlying writer
    pub fn finish(self) -> BsaResult<W> {
        let Self {
            mut writer,
            entries,
            names: _,
        } = self;

        let filenum = u32::try_from(entries.len()).map_err(|_| BsaError::ArchiveTooLarge)?;

        // The directory must be sorted by (low, high) hash.
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&i| {
            let hash = entries[i].hash;
            (hash as u32, (hash >> 32) as u32)
        });

        // Directory size: 12 bytes per file (size/offset + name offset) plus
        // the NUL-terminated string table.
        let mut dirsize = 12 * u64::from(filenum);
        for entry in &entries {
            dirsize += entry.name.len() as u64 + 1;
        }
        let dirsize = u32::try_from(dirsize).map_err(|_| BsaError::ArchiveTooLarge)?;

        // All absolute file offsets must fit in 32 bits.
        let data_offset = HEADER_SIZE + u64::from(dirsize) + HASH_SIZE * u64::from(filenum);
        let data_size: u64 = entries.iter().map(|entry| u64::from(entry.size)).sum();
        if data_offset + data_size > u64::from(u32::MAX) {
            return Err(BsaError::ArchiveTooLarge);
        }

        // Magic header, directory size and file count
        writer.write_all(&MAGIC_HEADER)?;
        writer.write_all(&dirsize.to_le_bytes())?;
        writer.write_all(&filenum.to_le_bytes())?;

        // File size and data offset records (offsets are relative to the
        // data section)
        let mut offset: u32 = 0;
        for &i in &order {
            let entry = &entries[i];
            writer.write_all(&entry.size.to_le_bytes())?;
            writer.write_all(&offset.to_le_bytes())?;
            offset = offset
                .checked_add(entry.size)
                .ok_or(BsaError::ArchiveTooLarge)?;
        }

        // Filename offsets within the string table
        let mut name_offset: u32 = 0;
        for &i in &order {
            writer.write_all(&name_offset.to_le_bytes())?;
            name_offset = name_offset
                .checked_add(entries[i].name.len() as u32 + 1)
                .ok_or(BsaError::ArchiveTooLarge)?;
        }

        // String table
        for &i in &order {
            writer.write_all(&entries[i].name)?;
            writer.write_all(&[0])?;
        }

        // Hash table
        for &i in &order {
            writer.write_all(&entries[i].hash.to_le_bytes())?;
        }

        // File data
        for &i in &order {
            let entry = &entries[i];
            match &entry.source {
                Source::Path(path) => {
                    let mut reader = BufReader::new(fs::File::open(path)?);
                    let written = std::io::copy(&mut reader, &mut writer)?;
                    if written != u64::from(entry.size) {
                        return Err(BsaError::BytesWritten {
                            expected: entry.size,
                            actual: written as usize,
                        });
                    }
                }
                Source::Data(data) => writer.write_all(data)?,
            }
        }

        writer.flush()?;
        Ok(writer)
    }
}

/// Raw archive-name bytes for a local path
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BsaReader;
    use std::io::Cursor;

    #[test]
    fn writes_sorted_hash_table() {
        let mut writer = BsaWriter::new(Vec::new());
        writer.add_file_data("zzz.txt", vec![1]).unwrap();
        writer.add_file_data("aaa.txt", vec![2]).unwrap();
        writer.add_file_data("mmm.txt", vec![3]).unwrap();
        let bytes = writer.finish().unwrap();

        let dirsize = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let filenum = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let hashes: Vec<u64> = (0..filenum)
            .map(|i| {
                let start = 12 + dirsize + i * 8;
                u64::from_le_bytes(bytes[start..start + 8].try_into().unwrap())
            })
            .collect();

        assert!(hashes.windows(2).all(|pair| {
            let key = |hash: u64| (hash as u32, (hash >> 32) as u32);
            key(pair[0]) <= key(pair[1])
        }));

        let reader = BsaReader::read_header(Cursor::new(bytes)).unwrap();
        let mut names: Vec<&[u8]> = reader
            .files()
            .iter()
            .map(|file| file.name.as_slice())
            .collect();
        names.sort_unstable();
        assert_eq!(names, [b"aaa.txt".as_slice(), b"mmm.txt", b"zzz.txt"]);
    }
}
