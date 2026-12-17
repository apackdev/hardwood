//! Any files, given to everything that opens a database.
//!
//! What is held, and how changed files are made to be taken for a database's, is said where the code is:
//! `hardwood_checks::files`. Run, like `any_bytes`, with a limit on any one allocation: the files are some hundred
//! kilobytes and a segment of one megabyte, on a disk that has room for eight, so one of sixteen is none they bound.
//!
//! ```text
//! cargo +nightly fuzz run any_files -- -malloc_limit_mb=16 -max_len=385
//! ```
#![no_main]

use libfuzzer_sys::fuzz_target;

// holds: file.any-bytes-safe
fuzz_target!(|data: &[u8]| hardwood_checks::files::any_files(data));
