//! Round-trip and error handling tests for the BSA reader and writer
use std::io::Cursor;

use bsatoollib::{BsaError, BsaReader, BsaWriter};

#[test]
fn round_trip_multiple_files() -> Result<(), BsaError> {
    let mut writer = BsaWriter::new(Vec::new());
    writer.add_file_data("hello.txt", b"hello world".to_vec())?;
    writer.add_file_data("dir/nested.bin", vec![0, 1, 2, 3, 255])?;
    writer.add_file_data("empty.dat", Vec::new())?;

    let bytes = writer.finish()?;
    let mut reader = BsaReader::read_header(Cursor::new(bytes))?;

    assert_eq!(reader.len(), 3);
    assert_eq!(reader.files()[0].name, "hello.txt");
    assert_eq!(reader.files()[1].name, "dir\\nested.bin");
    assert_eq!(reader.files()[2].name, "empty.dat");

    // Data offsets are cumulative (reader offsets are absolute)
    assert_eq!(
        reader.files()[1].offset - reader.files()[0].offset,
        reader.files()[0].file_size as u32
    );
    assert_eq!(
        reader.files()[2].offset - reader.files()[1].offset,
        reader.files()[1].file_size as u32
    );

    assert_eq!(reader.get_file_data("hello.txt")?, b"hello world");
    assert_eq!(
        reader.get_file_data("dir\\nested.bin")?,
        vec![0, 1, 2, 3, 255]
    );
    assert_eq!(reader.get_file_data("empty.dat")?, Vec::<u8>::new());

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
    assert!(name.ends_with("sample.txt"));
    assert_eq!(reader.get_file_data(&name)?, b"from disk");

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
