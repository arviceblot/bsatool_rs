//! BSA related errors
use thiserror::Error;

/// BSA Error types
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum BsaError {
    /// An I/O error occurred while reading or writing the archive
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A file name in the archive is not valid UTF-8
    #[error(transparent)]
    Utf8(#[from] std::str::Utf8Error),
    /// The file is too small to contain a BSA header
    #[error("File too small to be a valid BSA: {0} bytes")]
    TooSmall(u64),
    /// The magic/version header is not a supported BSA header
    #[error("Unrecognized BSA header")]
    BadHeader,
    /// The directory block does not fit in the archive
    #[error("Directory information larger than entire archive, file may be corrupt")]
    DirSize,
    /// The directory block is internally inconsistent
    #[error("BSA directory is malformed")]
    MalformedDirectory,
    /// A file offset points outside the archive
    #[error("Archive contains offsets outside itself")]
    OffsetOutside,
    /// The requested file name is not present in the archive
    #[error("File not found in archive: {0}")]
    FileNotFound(String),
    /// The requested file index is out of bounds
    #[error("File index out of bounds: {0}")]
    IndexOutOfBounds(usize),
    /// The same normalized file name was added twice
    #[error("Duplicate file name in archive: {0}")]
    DuplicateFile(String),
    /// A single file is larger than the format allows
    #[error("File is too large for the BSA format: {0} bytes")]
    FileTooLarge(u64),
    /// The archive exceeds the 32-bit offset limit of the format
    #[error("Archive is too large for the BSA format")]
    ArchiveTooLarge,
    /// The reader stopped at an unexpected position in the archive
    #[error("Read file positions should be {expected} but was {actual}")]
    Position {
        /// Expected stream position
        expected: u64,
        /// Actual stream position
        actual: u64,
    },
    /// A file's data changed size between queuing and writing
    #[error("Expected to write {expected} bytes but was {actual}")]
    BytesWritten {
        /// Size recorded when the file was queued
        expected: u32,
        /// Number of bytes actually copied
        actual: usize,
    },
}

/// Result type using BsaErrors
pub type BsaResult<T, E = BsaError> = std::result::Result<T, E>;
