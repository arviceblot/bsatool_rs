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
/// Names are treated as opaque bytes: ASCII letters are lowercased, `/` and
/// `\` both become `\`, and empty or `.` components are dropped. Non-ASCII
/// bytes are preserved unchanged.
pub(crate) fn normalize_name(name: &[u8]) -> Vec<u8> {
    let mut normalized = Vec::with_capacity(name.len());
    for component in name.split(|&byte| byte == b'/' || byte == b'\\') {
        if component.is_empty() || component == b"." {
            continue;
        }
        if !normalized.is_empty() {
            normalized.push(b'\\');
        }
        normalized.extend_from_slice(component);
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
pub(crate) fn hash_name(name: &[u8]) -> u64 {
    let half = name.len() / 2;

    let mut low = 0u32;
    let mut off = 0u32;
    for &byte in &name[..half] {
        low ^= u32::from(byte) << (off & 0x1f);
        off += 8;
    }

    let mut high = 0u32;
    let mut off = 0u32;
    for &byte in &name[half..] {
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
        assert_eq!(normalize_name(b"Textures/Foo.DDS"), b"textures\\foo.dds");
        assert_eq!(normalize_name(b"a\\b/c"), b"a\\b\\c");
        assert_eq!(normalize_name(b"./a//b/"), b"a\\b");
        assert_eq!(
            normalize_name(b"textures\\caf\xe9.dds"),
            b"textures\\caf\xe9.dds"
        );
    }

    #[test]
    fn hashes_match_production_archives() {
        // Reference values read from the hash tables of the retail
        // Morrowind, Tribunal and Bloodmoon archives.
        assert_eq!(
            hash_name(b"meshes\\m\\probe_journeyman_01.nif"),
            0xbb50_0695_0002_0336
        );
        assert_eq!(
            hash_name(b"textures\\menu_rightbuttonup_top.dds"),
            0x0b06_52b8_000a_254f
        );
        assert_eq!(
            hash_name(b"meshes\\i\\act_sotha_powertubes.nif"),
            0x16ca_84d1_0123_040b
        );
        assert_eq!(
            hash_name(b"textures\\c_nordic02_upperarm.dds"),
            0x032e_6842_0026_0632
        );
    }
}
