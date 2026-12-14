//! On-disk format constants and helpers shared by the reader and writer.

/// Magic/version bytes at the start of every supported BSA archive.
pub(crate) const MAGIC_HEADER: [u8; 4] = [0x00, 0x01, 0x00, 0x00];

/// Size of the archive header in bytes.
pub(crate) const HEADER_SIZE: u64 = 12;

/// Size of a single file record (size and data offset) in bytes.
pub(crate) const FILE_RECORD_SIZE: u64 = 8;

/// Size of a single name offset entry in bytes.
pub(crate) const NAME_OFFSET_SIZE: u64 = 4;

/// Size of a single hash table entry in bytes.
pub(crate) const HASH_SIZE: u64 = 8;

/// Normalize a file name to the form stored in a BSA archive.
///
/// Stored names are ASCII-lowercased and use `\` as the path separator.
pub(crate) fn normalize_name(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for component in name.split(['/', '\\']) {
        if component.is_empty() || component == "." {
            continue;
        }
        if !normalized.is_empty() {
            normalized.push('\\');
        }
        normalized.push_str(component);
    }
    normalized.make_ascii_lowercase();
    normalized
}

/// Calculate the 64-bit BSA hash for a file name.
///
/// The hash is the one used by Morrowind and OpenMW: the low 32 bits are
/// folded from the first half of the name, and the high 32 bits are a
/// rotating fold over the second half. The name must already be normalized
/// (see [`normalize_name`]) and must not include the trailing NUL byte.
///
/// The directory block of a valid archive is sorted by
/// `(hash as u32, hash >> 32)`.
pub(crate) fn hash_name(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let half = bytes.len() / 2;

    let mut low = 0u32;
    let mut off = 0u32;
    for &byte in &bytes[..half] {
        low ^= u32::from(byte) << (off & 0x1f);
        off += 8;
    }

    let mut high = 0u32;
    let mut off = 0u32;
    for &byte in &bytes[half..] {
        let temp = u32::from(byte) << (off & 0x1f);
        high ^= temp;
        high = high.rotate_right(temp & 0x1f);
        off += 8;
    }

    u64::from(low) | (u64::from(high) << 32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize_name("Textures/Foo.DDS"), "textures\\foo.dds");
        assert_eq!(normalize_name("a\\b/c"), "a\\b\\c");
        assert_eq!(normalize_name("./a//b/"), "a\\b");
    }

    #[test]
    fn hashes_match_production_archives() {
        // Reference values read from the hash tables of the retail
        // Morrowind, Tribunal and Bloodmoon archives.
        assert_eq!(
            hash_name("meshes\\m\\probe_journeyman_01.nif"),
            0xbb50_0695_0002_0336
        );
        assert_eq!(
            hash_name("textures\\menu_rightbuttonup_top.dds"),
            0x0b06_52b8_000a_254f
        );
        assert_eq!(
            hash_name("meshes\\i\\act_sotha_powertubes.nif"),
            0x16ca_84d1_0123_040b
        );
        assert_eq!(
            hash_name("textures\\c_nordic02_upperarm.dds"),
            0x032e_6842_0026_0632
        );
    }
}
