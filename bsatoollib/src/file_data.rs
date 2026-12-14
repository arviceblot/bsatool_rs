//! BSA file data types

/// Helper data struct for storing info related to a file with a BSA
#[derive(Debug)]
pub struct BsaFileData {
    /// Expected size of the file in bytes
    pub file_size: usize,
    /// Offset of the file in bytes from the start of the BSA
    pub offset: u32,
    /// Name of the file
    pub name: String,
}
