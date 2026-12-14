//! BSA file data types
use std::borrow::Cow;
use std::fmt;

/// Helper data struct for storing info related to a file within a BSA
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BsaFileData {
    /// Expected size of the file in bytes
    pub file_size: usize,
    /// Absolute offset of the file in bytes from the start of the BSA
    pub offset: u32,
    /// Raw name bytes as stored in the archive
    ///
    /// BSA names are byte strings, not text: they are usually ASCII, but
    /// older tools may store them in a legacy code page. Use
    /// [`BsaFileData::name_lossy`] for display.
    pub name: Vec<u8>,
}

impl BsaFileData {
    /// The file name decoded as UTF-8, if it is valid UTF-8
    pub fn name_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.name).ok()
    }

    /// The file name decoded as UTF-8, replacing invalid sequences
    pub fn name_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.name)
    }
}

impl fmt::Display for BsaFileData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name_lossy())
    }
}
