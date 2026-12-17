//! `file.any-bytes-safe`, for what lies behind a root, run on every push: what the fuzz target `any_files` runs, on
//! changes drawn from seeds, and every input that ever made it panic.

use hardwood_checks::Drawn;
use hardwood_checks::files::any_files;

/// An input from a seed: whose files are changed, sealed after in seven of eight, and a few changes, one in ten of them
/// made after the sealing.
fn drawn(seed: u64) -> Vec<u8> {
    let mut drawn = Drawn::new(seed);
    let sealed = !drawn.once_in(8);
    let mut bytes = vec![drawn.below(3) as u8 | u8::from(!sealed) << 2];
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
fn files_from_a_first_seven_hundred_seeds_are_opened_without_a_panic() {
    files_from(0..700);
}

#[test]
fn files_from_a_second_seven_hundred_seeds_are_opened_without_a_panic() {
    files_from(700..1_400);
}

#[test]
fn files_from_a_third_seven_hundred_seeds_are_opened_without_a_panic() {
    files_from(1_400..2_100);
}

/// The long run of the same, for the nightly: what the three above run on every push, over as many seeds again many
/// times over.
#[test]
#[ignore = "takes minutes: the nightly runs it"]
fn files_from_sixty_thousand_seeds_are_opened_without_a_panic() {
    files_from(2_100..60_000);
}

/// Files nobody changed, and none of their bytes: each of the databases, sealed and not.
#[test]
fn files_not_changed_and_no_input_are_opened() {
    any_files(&[]);
    for how in 0..8 {
        any_files(&[how]);
    }
}
