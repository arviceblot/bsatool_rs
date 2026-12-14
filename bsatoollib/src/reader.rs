//! BSA file reader
use crate::error::*;
use crate::file_data::BsaFileData;
use crate::MAGIC_HEADER;
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    ops::Index,
    slice::SliceIndex,
};

/// BSA Reader
#[derive(Debug)]
pub struct BsaReader<R> {
    reader: R,
    /// File index lookup table by BSA file name
    lookup: HashMap<String, u32>,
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

    /// Get file data, mainly from header
    #[inline(always)]
    pub fn files(&self) -> &Vec<BsaFileData> {
        &self.files
    }

    /// Check whether a given file name exists within the BSA
    #[inline(always)]
    pub fn exists(&self, file: &str) -> bool {
        self.lookup.contains_key(file)
    }

    /// Get BsaFileData item by index
    #[inline(always)]
    pub fn get(&self, index: usize) -> Option<&BsaFileData> {
        self.files.get(index)
    }

    /// Get file name by index
    pub fn get_file_name(&self, index: usize) -> &str {
        self.files.get(index).unwrap().name.as_str()
    }

    // Get the index of a given file name, or None if not found
    fn get_index(&self, file: &str) -> BsaResult<u32> {
        match self.lookup.get(file) {
            Some(&index) => Ok(index),
            None => Err(BsaError::FileNotFound(file.to_string())),
        }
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
    /// Init BsaReader by heading the file header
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

            if buff[..4] != *MAGIC_HEADER {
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

        // Read the offset info into a temporary buffer
        let mut offsets: Vec<u32> = Vec::with_capacity(filenum as usize);
        let mut offsets_buffer = vec![0; 12 * filenum as usize];
        reader.read_exact(&mut offsets_buffer)?;
        let mut buff: [u8; 4];
        for b in (0..12 * filenum as usize).step_by(4) {
            buff = offsets_buffer[b..b + 4].try_into().unwrap();
            offsets.push(u32::from_le_bytes(buff));
        }

        // Read the string table
        let mut buff: Vec<u8> = vec![0; dirsize as usize - 12 * filenum as usize]; //dirsize as usize - 12 * filenum as usize];
        reader.read_exact(&mut buff)?;
        let string_buf = String::from_utf8(buff).unwrap();
        let string_vec = string_buf.split('\0').collect::<Vec<&str>>();

        // Check our position
        if reader.stream_position()? != 12 + dirsize as u64 {
            return Err(BsaError::Position {
                expected: 12 + dirsize,
                actual: reader.stream_position()?,
            });
        }

        // Calculate the offset of the data buffer. All file offsets are
        // relative to this. 12 header bytes + directory + hash table (skipped)
        let file_data_offset = 12 + dirsize + 8 * filenum;

        // Set up the the FileStruct table
        let mut lookup: HashMap<String, u32> = HashMap::new();
        let mut files = vec![];
        for i in 0..filenum {
            let fs = BsaFileData {
                file_size: offsets[i as usize * 2] as usize,
                offset: offsets[i as usize * 2 + 1] + file_data_offset,
                name: string_vec[i as usize].to_string(),
            };

            if fs.offset as u64 + fs.file_size as u64 > fsize {
                return Err(BsaError::OffsetOutside);
            }
            lookup.insert(fs.name.to_string(), i);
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
        let fs = self.files.get(i as usize).unwrap();

        self.reader.seek(SeekFrom::Start(fs.offset as u64))?;
        let mut buf = vec![0u8; fs.file_size];
        self.reader.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Get BsaFileData and file data bytes by index
    pub fn get_file_with_data(&mut self, index: usize) -> BsaResult<(&BsaFileData, Vec<u8>)> {
        let fs = self.files.get(index).unwrap();

        self.reader.seek(SeekFrom::Start(fs.offset as u64))?;
        let mut buf = vec![0u8; fs.file_size];
        self.reader.read_exact(&mut buf)?;
        Ok((fs, buf))
    }
}
