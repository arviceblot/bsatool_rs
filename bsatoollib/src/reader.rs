//! BSA file reader
use crate::error::{BsaError, BsaResult};
use crate::file_data::BsaFileData;
use crate::MAGIC_HEADER;
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    ops::Index,
    slice::SliceIndex,
};

/// BSA reader
///
/// Owns a reader over a BSA file and provides access to the files it
/// contains. The header is read and validated by [`BsaReader::read_header`].
#[derive(Debug)]
pub struct BsaReader<R> {
    reader: R,
    /// File index lookup table by BSA file name
    lookup: HashMap<String, usize>,
    /// File data stored in original order
    files: Vec<BsaFileData>,
}

impl<R> BsaReader<R> {
    /// Number of files contained in this BSA
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether this BSA contains no files
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// File metadata in original archive order
    #[inline(always)]
    pub fn files(&self) -> &[BsaFileData] {
        &self.files
    }

    /// Check whether a given file name exists within the BSA
    #[inline(always)]
    pub fn exists(&self, file: &str) -> bool {
        self.lookup.contains_key(file)
    }

    /// Get file metadata by index
    #[inline(always)]
    pub fn get(&self, index: usize) -> Option<&BsaFileData> {
        self.files.get(index)
    }

    /// Get the index of a given file name
    pub fn get_index(&self, file: &str) -> BsaResult<usize> {
        self.lookup
            .get(file)
            .copied()
            .ok_or_else(|| BsaError::FileNotFound(file.to_string()))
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

impl<R: Read + Seek> BsaReader<R> {
    /// Read and validate the BSA header
    pub fn read_header(mut reader: R) -> BsaResult<Self> {
        // Total archive size
        let fsize = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(0))?;
        if fsize < 12 {
            return Err(BsaError::TooSmall(fsize));
        }

        // Get essential header numbers
        let dirsize: u32;
        let filenum: u32;
        {
            // First 12 bytes
            let mut buff = [0u8; 4];
            reader.read_exact(&mut buff)?;

            if buff[..] != *MAGIC_HEADER {
                return Err(BsaError::BadHeader);
            }

            // Total number of bytes used in size/offset-table + filename
            // sections. AKA hashOffset.
            reader.read_exact(&mut buff)?;
            dirsize = u32::from_le_bytes(buff);

            // Number of files
            reader.read_exact(&mut buff)?;
            filenum = u32::from_le_bytes(buff);
        }

        // Each file must take up at least 21 bytes of data in the bsa. So
        // if files*21 overflows the file size then we are guaranteed that
        // the archive is corrupt.
        if (filenum as u64 * 21 > (fsize - 12))
            || (dirsize as u64 + 8 * filenum as u64 > (fsize - 12))
        {
            return Err(BsaError::DirSize);
        }

        // The size/offset table has 12 bytes per file, so the string table
        // cannot be smaller than that.
        if (dirsize as usize) < 12 * filenum as usize {
            return Err(BsaError::DirSize);
        }

        // Read the size/offset records (8 bytes per file) followed by the
        // filename offset table (4 bytes per file).
        let mut records = vec![0u8; 8 * filenum as usize];
        reader.read_exact(&mut records)?;
        let mut name_offsets = vec![0u8; 4 * filenum as usize];
        reader.read_exact(&mut name_offsets)?;

        // Read the string table
        let mut string_table = vec![0u8; dirsize as usize - 12 * filenum as usize];
        reader.read_exact(&mut string_table)?;
        let string_table = String::from_utf8(string_table)?;
        let names: Vec<&str> = string_table.split('\0').collect();

        // Check our position
        if reader.stream_position()? != 12 + dirsize as u64 {
            return Err(BsaError::Position {
                expected: 12 + dirsize,
                actual: reader.stream_position()?,
            });
        }

        // Calculate the offset of the data buffer. All file offsets are
        // relative to this. 12 header bytes + directory + hash table (skipped)
        let file_data_offset: u32 = (12 + dirsize as u64 + 8 * filenum as u64)
            .try_into()
            .map_err(|_| BsaError::DirSize)?;

        // Set up the file table
        let mut lookup: HashMap<String, usize> = HashMap::with_capacity(filenum as usize);
        let mut files: Vec<BsaFileData> = Vec::with_capacity(filenum as usize);
        for (i, record) in records.as_chunks::<8>().0.iter().enumerate() {
            let file_size = u32::from_le_bytes(record[0..4].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(record[4..8].try_into().unwrap())
                .checked_add(file_data_offset)
                .ok_or(BsaError::OffsetOutside)?;
            let name = names
                .get(i)
                .ok_or(BsaError::MalformedDirectory)?
                .to_string();

            let fs = BsaFileData {
                file_size,
                offset,
                name,
            };

            if fs.offset as u64 + fs.file_size as u64 > fsize {
                return Err(BsaError::OffsetOutside);
            }
            lookup.insert(fs.name.clone(), i);
            files.push(fs);
        }

        Ok(Self {
            reader,
            lookup,
            files,
        })
    }

    /// Get the file bytes for a given file name within the BSA
    pub fn get_file_data(&mut self, file: &str) -> BsaResult<Vec<u8>> {
        let i = self.get_index(file)?;
        self.get_file_data_by_index(i)
    }

    /// Get the file bytes for the file at the given index
    pub fn get_file_data_by_index(&mut self, index: usize) -> BsaResult<Vec<u8>> {
        let (offset, size) = {
            let fs = self
                .files
                .get(index)
                .ok_or(BsaError::IndexOutOfBounds(index))?;
            (fs.offset, fs.file_size)
        };

        self.reader.seek(SeekFrom::Start(offset as u64))?;
        let mut buf = vec![0u8; size];
        self.reader.read_exact(&mut buf)?;
        Ok(buf)
    }
}
