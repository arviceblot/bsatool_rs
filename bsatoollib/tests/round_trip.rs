//! Round-trip and error handling tests for the BSA reader and writer
use std::io::{Cursor, Read};

use bsatoollib::{BsaError, BsaReader, BsaWriter};

fn find<'a>(reader: &'a BsaReader<Cursor<Vec<u8>>>, name: &[u8]) -> &'a bsatoollib::BsaFileData {
    reader
        .files()
        .iter()
        .find(|file| file.name == name)
        .unwrap_or_else(|| panic!("{} not found", String::from_utf8_lossy(name)))
}

#[test]
fn round_trip_multiple_files() -> Result<(), BsaError> {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("hello.txt", b"hello world".to_vec())?;
    writer.add_file_data("dir/nested.bin", vec![0, 1, 2, 3, 255])?;
    writer.add_file_data("empty.dat", Vec::new())?;

    let bytes = writer.finish()?;
    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;

    assert_eq!(reader.len(), 3);
    assert!(!reader.is_empty());
    assert_eq!(find(&reader, b"hello.txt").file_size, 11);
    assert_eq!(find(&reader, b"dir\\nested.bin").file_size, 5);
    assert_eq!(find(&reader, b"empty.dat").file_size, 0);

    assert_eq!(reader.get_file_data("hello.txt")?, b"hello world");
    assert_eq!(
        reader.get_file_data("dir\\nested.bin")?,
        vec![0, 1, 2, 3, 255]
    );
    assert_eq!(reader.get_file_data("empty.dat")?, Vec::<u8>::new());

    Ok(())
}

#[test]
fn lookup_is_case_insensitive() -> Result<(), BsaError> {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("Textures/Foo.DDS", vec![1, 2, 3])?;
    let bytes = writer.finish()?;
    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;

    assert_eq!(reader.files()[0].name, b"textures\\foo.dds".to_vec());
    for name in ["textures\\foo.dds", "TEXTURES/FOO.DDS", "Textures\\Foo.Dds"] {
        assert!(reader.exists(name), "{name}");
        assert_eq!(reader.get_file_data(name)?, vec![1, 2, 3]);
    }

    Ok(())
}

#[test]
fn round_trips_non_utf8_names() -> Result<(), BsaError> {
    // A CP1252 name ("café") is not valid UTF-8 but must round-trip exactly.
    let raw = b"textures\\caf\xe9.dds".to_vec();
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data(&raw, vec![1, 2, 3])?;
    let bytes = writer.finish()?;

    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;
    assert_eq!(reader.files()[0].name, raw);
    assert_eq!(reader.files()[0].name_str(), None);
    assert_eq!(reader.files()[0].name_lossy(), "textures\\caf\u{fffd}.dds");
    assert!(reader.exists_bytes(b"TEXTURES/CAF\xe9.DDS"));
    assert_eq!(
        reader.get_file_data_bytes(b"textures/caf\xe9.dds")?,
        vec![1, 2, 3]
    );

    Ok(())
}

#[test]
fn streaming_reader_yields_exact_bytes() -> Result<(), BsaError> {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("a.bin", vec![1, 2, 3])?;
    writer.add_file_data("b.bin", vec![4, 5])?;
    let bytes = writer.finish()?;
    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;

    let mut first = Vec::new();
    reader.get_file_reader("a.bin")?.read_to_end(&mut first)?;
    assert_eq!(first, vec![1, 2, 3]);

    // The archive is usable again once the borrowed reader is dropped.
    let mut second = Vec::new();
    reader.get_file_reader("b.bin")?.read_to_end(&mut second)?;
    assert_eq!(second, vec![4, 5]);

    Ok(())
}

#[test]
fn honors_name_offset_table() -> Result<(), BsaError> {
    // One file whose name is not the first string in the string table.
    let string_table = b"unused\0target.txt\0";
    let dirsize = 12 + string_table.len();
    let data = b"abc";
    let data_start = 12 + dirsize + 8;

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]);
    bytes.extend_from_slice(&(dirsize as u32).to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    // size + relative data offset
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    // name offset into the string table
    bytes.extend_from_slice(&7u32.to_le_bytes());
    bytes.extend_from_slice(string_table);
    // hash table
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(data);

    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;
    assert_eq!(reader.files()[0].name, b"target.txt".to_vec());
    assert_eq!(reader.files()[0].offset, data_start as u32);
    assert_eq!(reader.get_file_data("target.txt")?, data);

    Ok(())
}

#[test]
fn empty_archive_round_trip() -> Result<(), BsaError> {
    let writer = BsaWriter::new(Vec::new());
    let bytes = writer.finish()?;
    let reader = BsaReader::read_header(Cursor::new(bytes))?;
    assert_eq!(reader.len(), 0);
    assert!(reader.is_empty());
    Ok(())
}

#[test]
fn round_trip_file_from_disk() -> Result<(), BsaError> {
    let dir = std::env::temp_dir().join(format!(
        "bsatoollib-test-{}-{}",
        std::process::id(),
        "round_trip_file_from_disk"
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sample.txt");
    std::fs::write(&path, b"from disk").unwrap();

    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file(&path)?;
    let bytes = writer.finish()?;

    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;
    let name = reader.files()[0].name.clone();
    assert!(name.ends_with(b"sample.txt"));
    assert_eq!(reader.get_file_data_bytes(&name)?, b"from disk");

    std::fs::remove_dir_all(&dir).unwrap();
    Ok(())
}

#[test]
fn rejects_bad_headers() {
    assert!(matches!(
        BsaReader::read_header(Cursor::new(vec![0u8; 4])),
        Err(BsaError::TooSmall(4))
    ));
    assert!(matches!(
        BsaReader::read_header(Cursor::new(vec![0u8; 12])),
        Err(BsaError::BadHeader)
    ));
}

#[test]
fn rejects_duplicate_names() {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("dup.txt", vec![1]).unwrap();
    assert!(matches!(
        writer.add_file_data("DUP.TXT", vec![2]),
        Err(BsaError::DuplicateFile(_))
    ));
}

#[test]
fn rejects_out_of_bounds_index() -> Result<(), BsaError> {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("one.txt", vec![1])?;
    let bytes = writer.finish()?;

    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;
    assert!(matches!(
        reader.get_file_data_by_index(42),
        Err(BsaError::IndexOutOfBounds(42))
    ));
    assert!(matches!(
        reader.get_file_data("missing.txt"),
        Err(BsaError::FileNotFound(_))
    ));

    Ok(())
}
