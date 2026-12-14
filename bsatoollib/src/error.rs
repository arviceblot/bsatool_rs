//! BSA related errors
use thiserror::Error;

/// BSA Error types
#[derive(Error, Debug)]
#[allow(missing_docs)]
pub enum BsaError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("File too small to be a valid BSA: {0} bytes")]
    TooSmall(u64),
    #[error("Unrecognized BSA header")]
    BadHeader,
    #[error("Directory information larger than entire archive, file may be corrupt")]
    DirSize,
    #[error("BSA directory is malformed")]
    MalformedDirectory,
    #[error("Archive contains offsets outside itself")]
    OffsetOutside,
    #[error("File not found in archive: {0}")]
    FileNotFound(String),
    #[error("File index out of bounds: {0}")]
    IndexOutOfBounds(usize),
    #[error("Duplicate file name in archive: {0}")]
    DuplicateFile(String),
    #[error("File is too large for the BSA format: {0} bytes")]
    FileTooLarge(u64),
    #[error("Archive is too large for the BSA format")]
    ArchiveTooLarge,
    #[error("Read file positions should be {expected} but was {actual}")]
    Position { expected: u32, actual: u64 },
    #[error("Expected to write {expected} bytes but was {actual}")]
    BytesWritten { expected: u32, actual: usize },
}

/// Result type using BsaErrors
pub type BsaResult<T, E = BsaError> = std::result::Result<T, E>;
