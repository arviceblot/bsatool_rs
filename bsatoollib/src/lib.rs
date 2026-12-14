//! A simple library for using Bethesda BSA files.
//!
//! # Usage
//!
//! Reading a BSA file:
//!
//! ```no_run
//! use bsatoollib as bsa;
//! use std::fs::File;
//! use std::io::BufReader;
//!
//! let file = File::open("SomeFile.BSA").unwrap();
//! let archive = bsa::BsaReader::read_header(BufReader::new(file)).unwrap();
//!
//! // print all file names in the BSA
//! for file in archive.files() {
//!     println!("{}", file.name);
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
#![warn(
    missing_docs,
    rust_2018_idioms,
    missing_debug_implementations,
    rustdoc::broken_intra_doc_links
)]
pub mod error;
pub mod file_data;
pub mod reader;
pub mod writer;

pub use error::{BsaError, BsaResult};
pub use file_data::BsaFileData;
pub use reader::BsaReader;
pub use writer::BsaWriter;

pub(crate) const MAGIC_HEADER: &[u8] = &[0x0, 0x1, 0x0, 0x0];
