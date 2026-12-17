//! `file.any-bytes-safe`, for what lies behind a root, run on every push: what the fuzz target `any_files` runs, on
//! changes drawn from seeds, and every input that ever failed. In a build without checks, as `hardwood_checks::files` says:
//! `.github/workflows/ci.yml` runs it in release on every system, and the nightly its long run.
#![cfg(not(debug_assertions))]

use hardwood_checks::Drawn;
use hardwood_checks::files::any_files;

/// An input from a seed: whose files are changed, sealed after in seven of eight, and a few changes, one in ten of them
/// made after the sealing.
fn drawn(seed: u64) -> Vec<u8> {
    let mut drawn = Drawn::new(seed);
    let sealed = !drawn.once_in(8);
    let mut bytes = vec![drawn.below(4) as u8 | u8::from(!sealed) << 2];
    for _ in 0..[1, 1, 2, 3, 8][drawn.below(5) as usize] {
        let after = u8::from(drawn.once_in(10)) << 3;
        bytes.push(drawn.below(8) as u8 | after);
        bytes.extend((0..5).map(|_| drawn.number() as u8));
    }
    bytes
}

fn files_from(seeds: std::ops::Range<u64>) {
    for seed in seeds {
        any_files(&drawn(seed));
    }
}

// Three tests and not one, so that they run beside each other.
#[test]
fn files_from_a_first_two_thousand_seeds_are_opened_without_a_panic() {
    files_from(0..2_000);
}

#[test]
fn files_from_a_second_two_thousand_seeds_are_opened_without_a_panic() {
    files_from(2_000..4_000);
}

#[test]
fn files_from_a_third_two_thousand_seeds_are_opened_without_a_panic() {
    files_from(4_000..6_000);
}

/// The long run of the same, for the nightly: what the three above run on every push, over as many seeds again many
/// times over.
#[test]
#[ignore = "takes minutes: the nightly runs it"]
fn files_from_two_hundred_thousand_seeds_are_opened_without_a_panic() {
    files_from(6_000..200_000);
}

/// Files nobody changed, and none of their bytes: each of the databases, sealed and not.
#[test]
fn files_not_changed_and_no_input_are_opened() {
    any_files(&[]);
    for how in 0..8 {
        any_files(&[how]);
    }
}

/// What made it panic, or take memory without end, before it was mended: each input found by the runs above, by the
/// fuzzer or in review, and what it met. An input is changes to files this kernel makes, so what one of them meets moves where the
/// kernel comes to write those files another way; each thing it met is held where it was mended too.
const KEPT: &[&[u8]] = &[
    // A leaf's hash held to what the page said it hashes to, where a write changed it (a build with checks).
    &[
        2, 0, 255, 6, 36, 120, 238, 6, 90, 150, 255, 197, 188, 3, 130, 225, 45, 38, 156, 2, 46, 84, 94, 240, 28, 0,
        110, 137, 200, 218, 7, 3, 61, 234, 16, 27, 75, 9, 69, 179, 122, 255, 248, 4, 183, 4, 144, 23, 242,
    ],
    // A branch written over held to what a writer lays, where the page read was not (a build with checks).
    &[0, 1, 222, 6, 152, 140, 35, 1, 255, 73, 170, 18, 63, 3, 245, 252, 133, 195, 218],
    // The same, where what its parent says of it is not what its entries come to (a build with checks).
    &[
        0, 0, 30, 194, 47, 11, 117, 2, 29, 2, 163, 52, 111, 6, 33, 123, 138, 7, 201, 3, 103, 38, 15, 145, 174, 0, 101,
        100, 216, 67, 195, 3, 212, 228, 56, 238, 183, 0, 121, 125, 94, 54, 203, 3, 230, 42, 154, 67, 230,
    ],
    // Two leaves out of order joined: a key shorter than the prefix of the first and the last.
    &[
        0, 3, 249, 25, 245, 34, 47, 4, 205, 216, 5, 221, 191, 4, 130, 122, 112, 17, 136, 6, 71, 108, 134, 217, 160, 4,
        55, 115, 145, 103, 215, 3, 220, 56, 131, 118, 251, 5, 138, 0, 127, 239, 235, 3, 87, 189, 128, 108, 245,
    ],
    // The same, where one page was put where another was.
    &[1, 4, 173, 139, 206, 31, 60, 8, 20, 160, 120, 185, 195, 4, 13, 34, 18, 159, 87],
    // A space no page of the chain may say, written.
    &[
        0, 3, 240, 84, 156, 196, 160, 12, 239, 33, 73, 206, 246, 4, 205, 235, 15, 41, 189, 12, 190, 71, 122, 92, 75, 5,
        80, 131, 109, 217, 150, 3, 66, 139, 220, 190, 235, 8, 129, 24, 182, 38, 242, 4, 225, 55, 242, 124, 100,
    ],
    // A value that ends within the field its tree keeps a summary of.
    &[0, 6, 246, 173, 43, 249, 1, 4, 142, 194, 206, 164, 126],
    // A value that ends before that field begins.
    &[
        0, 4, 205, 4, 30, 90, 29, 1, 142, 82, 43, 174, 145, 4, 3, 59, 161, 94, 81, 11, 169, 18, 14, 54, 161, 4, 145,
        204, 33, 159, 210, 5, 98, 21, 235, 232, 128, 4, 63, 222, 11, 84, 209, 2, 235, 71, 249, 242, 244,
    ],
    // A link in the journal of a value far longer than the file, every page of which was listed: gigabytes.
    &[2, 5, 235, 187, 216, 27, 170],
    // A page of a commit before that names a child by the open write's number, taken for a page the write spilled where
    // every entry is gone into to hold what a commit stops using (a build with checks).
    &[80, 35, 67, 215, 9, 226, 236, 52, 91, 65, 237, 37, 195, 207],
    // The same, over two other changes.
    &[88, 52, 27, 102, 102, 102, 102, 102, 102, 102, 6, 91, 149, 211, 102],
    &[176, 100, 221, 88, 40, 100, 168, 153, 221, 88, 40],
    // A branch with no entries, read and written into: a search of it said that no key was there.
    &[168, 101, 248, 99, 167, 153, 118, 83, 30, 1, 0, 0, 0, 238, 66, 141, 250, 0, 101, 112, 111, 99, 104, 115, 74, 255],
    &[
        144, 130, 110, 227, 219, 118, 0, 40, 180, 169, 0, 0, 0, 0, 117, 78, 231, 77, 167, 114, 158, 1, 0, 0, 0, 0, 0,
        29, 246,
    ],
    // A page named by two entries of one branch (builds with checks, each at another of what they assert).
    &[0, 3, 22, 158, 15, 21, 0],
    &[0, 3, 22, 57, 15, 13, 0],
    &[0, 3, 22, 143, 13, 19, 0],
    // Counts as large as there are, summed (a build that checks its sums).
    &[0, 3, 22, 184, 15, 0, 1],
    &[0, 3, 22, 125, 14, 0, 1],
];

#[test]
fn every_input_that_ever_failed_is_opened() {
    for input in KEPT {
        any_files(input);
    }
}
