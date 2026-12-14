# AGENTS.md

Rust tooling for Bethesda BSA archives; only the TES III: Morrowind format is supported.

## Layout

- Root crate `bsatool_rs` (`src/main.rs`): clap-based CLI with `list`, `extract`, `extract-all`, `create`.
- `bsatoollib/`: the library crate (`reader`, `writer`, `error`, `file_data`, private `format` helpers), consumed by the CLI through a path dependency. It is versioned and published separately (CLI 0.4.2, lib 0.4.0).
- Root `Cargo.toml` is both the CLI package and the workspace root (`members = ["bsatoollib"]`, `resolver = "3"`). Shared metadata, dependencies and lints live under `[workspace.package]`, `[workspace.dependencies]` and `[workspace.lints]`. Run cargo from the repo root.
- Minimum supported Rust version: 1.85 (edition 2024).

## Commands

- Full test suite: `cargo test --workspace` (unit tests, integration tests in `bsatoollib/tests/round_trip.rs`, plus doctests).
- Plain `cargo test` at the root only tests the CLI package (which has no tests) and silently skips `bsatoollib` tests and doctests. Always pass `--workspace`.
- Single test: `cargo test -p bsatoollib --test round_trip round_trip_multiple_files`
- Format / lint: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Docs: `cargo doc --workspace --no-deps`
- CLI smoke test: `cargo run -- test.bsa list` (local archive, gitignored)

## Format quirks

- BSA headers use 32-bit sizes/offsets, so files or archives over 4 GiB are rejected (`BsaError::FileTooLarge`, `BsaError::ArchiveTooLarge`).
- Stored names are raw bytes, lowercased with `\` separators and `.`/empty components collapsed (`normalize_name`), so duplicate detection is case-insensitive for ASCII. Reader lookups normalize the same way, so `exists`/`get_file_data` accept any case and either separator. `BsaFileData::name` is a `Vec<u8>`; use `name_lossy()` for display.
- The directory block (size/offset records, name offsets, string table and hash table) is sorted by `(hash as u32, hash >> 32)` in valid archives; `BsaWriter` sorts on write and the retail Morrowind/Tribunal/Bloodmoon archives are all hash-sorted.
- The hash (`format::hash_name`) folds the first half of the name into the low 32 bits and rotating-folds the second half into the high 32 bits. It is computed over the name **without** a trailing NUL. Do not "simplify" it: unit tests pin values read from the retail archives.
- `BsaReader` reads names through the name-offset table (not by splitting the string table sequentially) and exposes absolute offsets. `BsaWriter` assigns data-section-relative offsets internally.
- Retail archives pack file data contiguously but may have a few overlapping extents (several names sharing bytes); readers must not assume entries are disjoint or stored in directory order.

## Conventions

- Workspace lints (`[workspace.lints]` in the root `Cargo.toml`) enable `missing_docs`, `missing_debug_implementations`, `unsafe_code = "forbid"`, broken intra-doc links and clippy `all`. New public items need doc comments and a `Debug` derive.
- `Cargo.lock` is committed (this workspace ships a binary). `*.bsa`, `resources/`, `resources_bak/`, `target/` are gitignored.
- `extract-all` fan-outs across `std::thread::scope` workers (`-j`, 0 = one per CPU), each with its own archive handle; the library `BsaReader` itself stays a single sequential reader.
- `test.bsa`, `test_file.bsa`, and `resources*/` are local scratch data, not fixtures; tests must generate their own archives (see `bsatoollib/tests/round_trip.rs`).
- `bsatoollib/target/` and `bsatoollib/Cargo.lock` are stale artifacts from standalone builds; ignore them and use the root workspace.
