//! Any files, given to everything that opens a database.
//!
//! What is held, and how changed files are made to be taken for a database's, is said where the code is:
//! `hardwood_checks::files`. Nothing it runs is `unsafe`, so it is run without the address sanitizer, which costs ten
//! inputs in eleven, with a limit on what it takes in all; and with the sanitizer for its limit on any one allocation:
//! the files are some hundred kilobytes and a segment of one megabyte, on a disk that has room for eight, so one of
//! sixteen is none they bound. It is begun from drawn inputs, as `.github/workflows/nightly.yml` does: from nothing,
//! it tries inputs too short to change anything.
//!
//! ```text
//! cargo +nightly fuzz run --release --sanitizer none any_files -- -rss_limit_mb=512 -len_control=0 -max_len=385
//! cargo +nightly fuzz run --release any_files -- -malloc_limit_mb=16 -len_control=0 -max_len=385
//! ```
#![no_main]

use libfuzzer_sys::fuzz_target;

// holds: file.any-bytes-safe
fuzz_target!(|data: &[u8]| hardwood_checks::files::any_files(data));
