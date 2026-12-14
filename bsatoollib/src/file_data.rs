//! BSA file data types

/// Helper data struct for storing info related to a file within a BSA
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BsaFileData {
    /// Expected size of the file in bytes
    pub file_size: usize,
    /// Absolute offset of the file in bytes from the start of the BSA
    pub offset: u32,
    /// Name of the file as stored in the archive (lowercase, `\` separators)
    pub name: String,
}
