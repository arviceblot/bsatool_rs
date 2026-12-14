//! A simple library for using Bethesda BSA files.
//!
//! Only the uncompressed TES III: Morrowind variant of the BSA format is
//! supported.
//!
//! # Usage
//!
//! Reading a BSA file:
//!
//! ```no_run
//! use bsatoollib as bsa;
//!
//! let archive = bsa::BsaReader::open("SomeFile.BSA").unwrap();
//!
//! // print all file names in the BSA
//! for file in archive.files() {
//!     println!("{}", file.name_lossy());
//! }
//! ```
//!
//! Writing a BSA file:
//!
//! ```no_run
//! use bsatoollib as bsa;
//! use std::fs::File;
//! use std::io::BufWriter;
//!
//! let output = BufWriter::new(File::create("SomeFile.BSA").unwrap());
//! let mut writer = bsa::BsaWriter::new(output);
//! writer.add_file("file1.txt").unwrap();
//! writer.finish().unwrap();
//! ```
#![forbid(unsafe_code)]

mod format;

pub mod error;
pub mod file_data;
pub mod reader;
pub mod writer;

pub use error::{BsaError, BsaResult};
pub use file_data::BsaFileData;
pub use reader::BsaReader;
pub use writer::BsaWriter;
