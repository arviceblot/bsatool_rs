//! BSA file reader
use crate::error::{BsaError, BsaResult};
use crate::file_data::BsaFileData;
use crate::format::{
    FILE_RECORD_SIZE, HASH_SIZE, HEADER_SIZE, MAGIC_HEADER, NAME_OFFSET_SIZE, normalize_name,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    ops::Index,
    path::Path,
    slice::SliceIndex,
};

/// BSA reader
///
/// Owns a reader over a BSA file and provides access to the files it
/// contains. The header is read and validated by [`BsaReader::read_header`].
///
/// File names are exposed as raw bytes in archive order: usually ASCII,
/// lowercased with `\` as the path separator. Methods that look files up by
/// name accept any case and either `\` or `/` as the separator.
#[derive(Debug)]
pub struct BsaReader<R> {
    reader: R,
    /// File index lookup table by normalized BSA file name
    lookup: HashMap<Vec<u8>, usize>,
    /// File data stored in archive order
    files: Vec<BsaFileData>,
}

impl BsaReader<BufReader<File>> {
    /// Open a BSA archive from a file path.
    ///
    /// This is a convenience wrapper around [`BsaReader::read_header`].
    pub fn open(path: impl AsRef<Path>) -> BsaResult<Self> {
        let file = File::open(path)?;
        Self::read_header(BufReader::new(file))
    }
}

impl<R> BsaReader<R> {
    /// Number of files contained in this BSA
    #[inline]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether this BSA contains no files
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// File metadata in archive order
    #[inline]
    pub fn files(&self) -> &[BsaFileData] {
        &self.files
    }

    /// Check whether a given file name exists within the BSA
    ///
    /// The lookup is case-insensitive for ASCII and accepts either `\` or
    /// `/` as the path separator.
    pub fn exists(&self, file: &str) -> bool {
        self.exists_bytes(file.as_bytes())
    }

    /// Check whether a given raw file name exists within the BSA
    pub fn exists_bytes(&self, file: &[u8]) -> bool {
        self.lookup.contains_key(&normalize_name(file))
    }

    /// Get file metadata by index
    #[inline]
    pub fn get(&self, index: usize) -> Option<&BsaFileData> {
        self.files.get(index)
    }

    /// Get file metadata by name
    ///
    /// The lookup is case-insensitive for ASCII and accepts either `\` or
    /// `/` as the path separator.
    pub fn get_by_name(&self, file: &str) -> Option<&BsaFileData> {
        self.get_by_name_bytes(file.as_bytes())
    }

    /// Get file metadata by raw name
    pub fn get_by_name_bytes(&self, file: &[u8]) -> Option<&BsaFileData> {
        self.lookup
            .get(&normalize_name(file))
            .and_then(|&index| self.files.get(index))
    }

    /// Get the index of a given file name
    ///
    /// The lookup is case-insensitive for ASCII and accepts either `\` or
    /// `/` as the path separator.
    pub fn get_index(&self, file: &str) -> BsaResult<usize> {
        self.get_index_bytes(file.as_bytes())
    }

    /// Get the index of a given raw file name
    pub fn get_index_bytes(&self, file: &[u8]) -> BsaResult<usize> {
        self.lookup
            .get(&normalize_name(file))
            .copied()
            .ok_or_else(|| BsaError::FileNotFound(String::from_utf8_lossy(file).into_owned()))
    }
}

impl<I, R> Index<I> for BsaReader<R>
where
    I: SliceIndex<[BsaFileData]>,
{
    type Output = I::Output;

    fn index(&self, index: I) -> &Self::Output {
        &self.files[index]
    }
}

impl<'a, R> IntoIterator for &'a BsaReader<R> {
    type Item = &'a BsaFileData;
    type IntoIter = std::slice::Iter<'a, BsaFileData>;

    fn into_iter(self) -> Self::IntoIter {
        self.files.iter()
    }
}

impl<R: Read + Seek> BsaReader<R> {
    /// Read and validate the BSA header
    pub fn read_header(mut reader: R) -> BsaResult<Self> {
        // Total archive size
        let fsize = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(0))?;
        if fsize < HEADER_SIZE {
            return Err(BsaError::TooSmall(fsize));
        }

        // First 12 bytes: magic, directory size and file count
        let mut header = [0u8; HEADER_SIZE as usize];
        reader.read_exact(&mut header)?;
        if header[..4] != MAGIC_HEADER {
            return Err(BsaError::BadHeader);
        }
        let dirsize = u64::from(u32::from_le_bytes(
            header[4..8].try_into().expect("4 byte slice"),
        ));
        let filenum = u64::from(u32::from_le_bytes(
            header[8..12].try_into().expect("4 byte slice"),
        ));

        // Each file must take up at least 21 bytes of data in the bsa. So
        // if files*21 overflows the file size then we are guaranteed that
        // the archive is corrupt.
        let body_size = fsize - HEADER_SIZE;
        if filenum * 21 > body_size
            || dirsize + HASH_SIZE * filenum > body_size
            // The size/offset table and name offset table have 12 bytes per
            // file, so the directory cannot be smaller than that.
            || dirsize < 12 * filenum
        {
            return Err(BsaError::DirSize);
        }

        // Bounded by the archive size checks above, so this conversion is
        // safe on every supported platform.
        let filenum = usize::try_from(filenum).map_err(|_| BsaError::DirSize)?;

        // Read the size/offset records (8 bytes per file), the filename
        // offset table (4 bytes per file) and the string table.
        let mut records = vec![0u8; filenum * FILE_RECORD_SIZE as usize];
        reader.read_exact(&mut records)?;
        let mut name_offsets = vec![0u8; filenum * NAME_OFFSET_SIZE as usize];
        reader.read_exact(&mut name_offsets)?;
        let string_table_size =
            usize::try_from(dirsize - 12 * filenum as u64).map_err(|_| BsaError::DirSize)?;
        let mut string_table = vec![0u8; string_table_size];
        reader.read_exact(&mut string_table)?;

        // Check our position
        let position = reader.stream_position()?;
        let expected = HEADER_SIZE + dirsize;
        if position != expected {
            return Err(BsaError::Position {
                expected,
                actual: position,
            });
        }

        // Calculate the offset of the data buffer. All file offsets are
        // relative to this: 12 header bytes + directory + hash table.
        let file_data_offset = u32::try_from(HEADER_SIZE + dirsize + HASH_SIZE * filenum as u64)
            .map_err(|_| BsaError::DirSize)?;

        // Set up the file table
        let mut lookup = HashMap::with_capacity(filenum);
        let mut files = Vec::with_capacity(filenum);
        for i in 0..filenum {
            let record = &records[i * 8..i * 8 + 8];
            let file_size = u32::from_le_bytes(record[0..4].try_into().expect("4 byte slice"));
            let relative_offset =
                u32::from_le_bytes(record[4..8].try_into().expect("4 byte slice"));
            let offset = relative_offset
                .checked_add(file_data_offset)
                .ok_or(BsaError::OffsetOutside)?;
            let file_size_usize = file_size as usize;

            if u64::from(offset) + u64::from(file_size) > fsize {
                return Err(BsaError::OffsetOutside);
            }

            let name_offset = u32::from_le_bytes(
                name_offsets[i * 4..i * 4 + 4]
                    .try_into()
                    .expect("4 byte slice"),
            ) as usize;
            let name_start = string_table
                .get(name_offset..)
                .ok_or(BsaError::MalformedDirectory)?;
            let name_len = name_start
                .iter()
                .position(|&byte| byte == 0)
                .ok_or(BsaError::MalformedDirectory)?;
            let name = name_start[..name_len].to_vec();

            let data = BsaFileData {
                file_size: file_size_usize,
                offset,
                name,
            };

            // Archives should not contain duplicate names; if one does, the
            // first entry wins for name lookups.
            lookup.entry(data.name.clone()).or_insert(i);
            files.push(data);
        }

        Ok(Self {
            reader,
            lookup,
            files,
        })
    }

    /// Get a reader for the file at the given index.
    ///
    /// The returned reader yields exactly the file's bytes and borrows this
    /// archive, so the archive cannot be used until it is dropped. This
    /// avoids buffering large files in memory.
    pub fn get_file_reader_by_index(&mut self, index: usize) -> BsaResult<impl Read + '_> {
        let (offset, size) = {
            let file = self
                .files
                .get(index)
                .ok_or(BsaError::IndexOutOfBounds(index))?;
            (file.offset, file.file_size)
        };

        self.reader.seek(SeekFrom::Start(u64::from(offset)))?;
        Ok((&mut self.reader).take(size as u64))
    }

    /// Get a reader for the named file.
    ///
    /// The lookup is case-insensitive for ASCII and accepts either `\` or
    /// `/` as the path separator.
    pub fn get_file_reader(&mut self, file: &str) -> BsaResult<impl Read + '_> {
        self.get_file_reader_bytes(file.as_bytes())
    }

    /// Get a reader for the file with the given raw name.
    pub fn get_file_reader_bytes(&mut self, file: &[u8]) -> BsaResult<impl Read + '_> {
        let index = self.get_index_bytes(file)?;
        self.get_file_reader_by_index(index)
    }

    /// Get the file bytes for a given file name within the BSA
    pub fn get_file_data(&mut self, file: &str) -> BsaResult<Vec<u8>> {
        self.get_file_data_bytes(file.as_bytes())
    }

    /// Get the file bytes for a given raw file name within the BSA
    pub fn get_file_data_bytes(&mut self, file: &[u8]) -> BsaResult<Vec<u8>> {
        let index = self.get_index_bytes(file)?;
        self.get_file_data_by_index(index)
    }

    /// Get the file bytes for the file at the given index
    pub fn get_file_data_by_index(&mut self, index: usize) -> BsaResult<Vec<u8>> {
        let size = self
            .files
            .get(index)
            .ok_or(BsaError::IndexOutOfBounds(index))?
            .file_size;
        let mut buffer = Vec::with_capacity(size);
        self.get_file_reader_by_index(index)?
            .read_to_end(&mut buffer)?;
        Ok(buffer)
    }
}
