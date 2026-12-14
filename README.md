# bsatool_rs

[![crates.io cli](https://img.shields.io/crates/v/bsatool_rs.svg)](https://crates.io/crates/bsatool_rs)
[![crates.io lib](https://img.shields.io/crates/v/bsatoollib.svg)](https://crates.io/crates/bsatoollib)
[![docs.rs](https://docs.rs/bsatoollib/badge.svg)](https://docs.rs/bsatoollib)

A Rust implementation of the OpenMW `bsatool`, with a reusable library crate
for reading and writing Bethesda BSA archives.

> **Note:** only the uncompressed BSA format used by TES III: Morrowind is
> supported.

## Install

Install the CLI with [cargo](https://doc.rust-lang.org/cargo/getting-started/installation.html):

```shell
cargo install bsatool_rs
```

### Library

The library is published separately on crates.io as `bsatoollib`:

```shell
cargo add bsatoollib
```

#### Example usage

```rust,no_run
use bsatoollib as bsa;

// Open an existing BSA file
let archive = bsa::BsaReader::open("SomeFile.BSA").unwrap();

// Print all file names in the BSA
for file in archive.files() {
    println!("{} ({} bytes)", file.name_lossy(), file.file_size);
}

// Look up a file by name; lookups are case-insensitive and accept / or \
let mut archive = archive;
let data = archive.get_file_data("textures/TX_MENU.DDS").unwrap();
```

Writing an archive:

```rust,no_run
use bsatoollib as bsa;
use std::fs::File;
use std::io::BufWriter;

let output = BufWriter::new(File::create("SomeFile.BSA").unwrap());
let mut writer = bsa::BsaWriter::new(output);
writer.add_file("textures/menu.dds").unwrap();
writer.add_file_data("readme.txt", b"hello".to_vec()).unwrap();
writer.finish().unwrap();
```

## Command line usage

```shell
# List every file in an archive
bsatool_rs Morrowind.bsa list

# List names, sizes and offsets
bsatool_rs Morrowind.bsa list --long

# Extract selected files (case-insensitive; / and \ are both accepted)
bsatool_rs Tribunal.bsa extract -e "meshes/i/act_sotha_powertubes.nif" -o out/

# Extract everything (one worker per CPU by default; -j 1 is sequential)
bsatool_rs Bloodmoon.bsa extract-all -o out/

# Create an archive, storing paths relative to a base directory
bsatool_rs my_mod.bsa create --base-dir my_mod/ -- $(find my_mod -type f)
```

Run `bsatool_rs --help` or `bsatool_rs <FILE> <COMMAND> --help` for the full
option list.

## Format notes

- Stored names are ASCII-lowercased with `\` separators, and the directory is
  sorted by the BSA hash, matching the retail Morrowind, Tribunal and
  Bloodmoon archives.
- Names are raw bytes (`BsaFileData::name`), since the format has no declared
  encoding. `name_str()` and `name_lossy()` are provided for display, and
  non-UTF-8 names (for example CP1252) round-trip unchanged.
- Archives are limited to 32-bit sizes and offsets by the format itself, so
  individual files and whole archives must stay below 4 GiB.
- `extract-all` refuses archive entries containing `..`, absolute paths or
  drive prefixes, so a malicious archive cannot write outside the output
  directory.

## Minimum supported Rust version

Rust 1.85 (the first release with edition 2024 support).

## Licensing

Since bsatool_rs is derivative work of OpenMW's bsatool, it is released under
the same license as the OpenMW code: GPL-3.0-only.

See [LICENSE](LICENSE) for the full text.
