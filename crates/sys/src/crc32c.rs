//! CRC32C by the processor's own instruction, where the processor has one (`docs/design.md`, Commit, durability
//! and recovery; Kernels).
//!
//! The format's [`hash::crc32c`] is the function: written from RFC 3720, with tables, for any processor. This is
//! the same function on every input, and nothing else is promised of it. It is here and not there because using
//! an instruction a processor may lack is `unsafe`, and the format holds none.
//!
//! - **x86-64:** `crc32`, of SSE4.2, which divides by the Castagnoli polynomial and no other.
//! - **AArch64:** `crc32cx` and `crc32cb`, of the CRC extension, optional in ARMv8.0 and in every one since.
//!
//! Each takes the sum so far and eight bytes, or one, and gives the sum with them gone in, as a step of the
//! tables does: the sum is carried inverted, the bytes of a word go in lowest first, which is the order they lie
//! in, and so the words are read little-endian whatever the machine is.
//!
//! **Three words at a step.** The instruction's answer is ready three cycles after it is asked, and a processor
//! begins one every cycle: a sum whose every step waits for the step before takes three cycles a word, and two in
//! three of what the processor could do is left undone. So a long input is taken as three runs one after another,
//! each summed on its own from nothing while the other two are, and the three sums are joined: a CRC is linear
//! over XOR, so the sum of a run and what follows it is the run's sum carried over as many zeros as what follows
//! is long, XORed with what follows summed from nothing. Carrying a sum over a fixed count of zeros is four
//! lookups in a table made for that count ([`Carry`]). It is how Intel's ISA-L and Adler's `crc32c.c` take the
//! sum, and what Gopal and others set out in *Fast CRC Computation for iSCSI Polynomial Using CRC32 Instruction*
//! (Intel, 2011); they join with a carry-less multiply, which is a second instruction to ask for, and the tables
//! ask for none.
//!
//! Whether the processor has it is asked of the processor as the program runs, since a program built for a kind
//! of processor runs on every one of the kind. The standard library asks once and remembers.

use hardwood_kernel::hash;

/// The CRC32C of `input` after `before`, which is the CRC32C of everything before it, or 0 if nothing is: what
/// [`hash::crc32c`] gives, on every input.
///
/// It is the processor's instruction where the processor has one, and [`hash::crc32c`] itself where it has not.
#[must_use]
pub fn crc32c(before: u32, input: &[u8]) -> u32 {
    match Instruction::here() {
        Some(instruction) => instruction.crc32c(before, input),
        None => hash::crc32c(before, input),
    }
}

/// That the processor this runs on has the instruction. One is made only by [`Instruction::here`], and only
/// where the processor said so: to hold one is to have asked.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
#[derive(Clone, Copy)]
struct Instruction(());

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
impl Instruction {
    /// One, if this processor has the instruction.
    fn here() -> Option<Instruction> {
        #[cfg(target_arch = "aarch64")]
        let has = std::arch::is_aarch64_feature_detected!("crc");
        #[cfg(target_arch = "x86_64")]
        let has = std::arch::is_x86_feature_detected!("sse4.2");
        has.then_some(Instruction(()))
    }

    fn crc32c(self, before: u32, input: &[u8]) -> u32 {
        #[cfg(test)]
        tests::TAKEN.with(|taken| taken.set(taken.get() + 1));
        // SAFETY: `by_instruction` is sound to call on a processor that has the feature it is built with, and
        // on no other. `self` is an `Instruction`, which only `Instruction::here` makes, and it makes one only
        // where the processor this runs on said it has that feature. A process does not move to another
        // processor of fewer features while it runs.
        unsafe { by_instruction(before, input) }
    }
}

/// A kind of processor that has no such instruction here: there is none to hold.
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
#[derive(Clone, Copy)]
enum Instruction {}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
impl Instruction {
    fn here() -> Option<Instruction> {
        None
    }

    fn crc32c(self, _before: u32, _input: &[u8]) -> u32 {
        match self {}
    }
}

/// The Castagnoli polynomial, reflected: the format's, which is not this crate's to read.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
const CASTAGNOLI: u32 = 0x82F6_3B78;

/// A sum carried over a fixed count of bytes of zeros: for each byte of the sum, where it lies in the sum, what
/// that byte alone comes to once the zeros have gone in. A CRC is linear over XOR, so the four are XORed.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
struct Carry([[u32; 256]; 4]);

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
impl Carry {
    /// The tables for `zeros` bytes of zeros.
    const fn over(zeros: usize) -> Carry {
        // What each bit of a sum comes to: a byte of zeros is eight steps of the division, with nothing going in.
        let mut bits = [0_u32; 32];
        let mut bit = 0;
        while bit < 32 {
            let mut crc = 1_u32 << bit;
            let mut gone = 0;
            while gone < zeros * 8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ CASTAGNOLI } else { crc >> 1 };
                gone += 1;
            }
            bits[bit] = crc;
            bit += 1;
        }
        let mut tables = [[0_u32; 256]; 4];
        let mut place = 0;
        while place < 4 {
            let mut byte = 0;
            while byte < 256 {
                let mut bit = 0;
                while bit < 8 {
                    if byte >> bit & 1 == 1 {
                        tables[place][byte] ^= bits[place * 8 + bit];
                    }
                    bit += 1;
                }
                byte += 1;
            }
            place += 1;
        }
        Carry(tables)
    }

    /// `crc` once the zeros have gone in.
    fn carried(&self, crc: u32) -> u32 {
        let [a, b, c, d] = crc.to_le_bytes();
        self.0[0][a as usize] ^ self.0[1][b as usize] ^ self.0[2][c as usize] ^ self.0[3][d as usize]
    }
}

/// How long each of three runs taken together is, longest first, and a sum carried over one of each length.
///
/// The first is a page's: a page of 4 KiB is summed around the four bytes that carry its sum, which leaves 4,088
/// after them, and three runs of 1,360 are all of that but its last word. The second is for what is shorter than
/// three of the first, a record of the journal or what is left of a page of another size: under three of it, a
/// sum is a word at a step, since joining three costs what some ten words do.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
static RUNS: [(usize, Carry); 2] = [(1360, Carry::over(1360)), (128, Carry::over(128))];

/// The sum with eight more bytes gone in.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "crc")]
#[inline]
fn word(crc: u32, eight: [u8; 8]) -> u32 {
    core::arch::aarch64::__crc32cd(crc, u64::from_le_bytes(eight))
}

/// The sum with one more byte gone in.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "crc")]
#[inline]
fn byte(crc: u32, byte: u8) -> u32 {
    core::arch::aarch64::__crc32cb(crc, byte)
}

/// The sum with eight more bytes gone in.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.2")]
#[inline]
fn word(crc: u32, eight: [u8; 8]) -> u32 {
    // The instruction's sum is 32 bits in a 64-bit register, the upper half zero going in and coming out.
    core::arch::x86_64::_mm_crc32_u64(u64::from(crc), u64::from_le_bytes(eight)) as u32
}

/// The sum with one more byte gone in.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.2")]
#[inline]
fn byte(crc: u32, byte: u8) -> u32 {
    core::arch::x86_64::_mm_crc32_u8(crc, byte)
}

/// Three words at a step while three runs of a length in [`RUNS`] are left, then eight bytes at a step, and what
/// is left after the last eight a byte at a step.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
#[cfg_attr(target_arch = "aarch64", target_feature(enable = "crc"))]
#[cfg_attr(target_arch = "x86_64", target_feature(enable = "sse4.2"))]
fn by_instruction(before: u32, mut input: &[u8]) -> u32 {
    let mut crc = !before;
    for (run, carry) in &RUNS {
        while input.len() >= 3 * run {
            let (first, rest) = input.split_at(*run);
            let (second, rest) = rest.split_at(*run);
            let (third, rest) = rest.split_at(*run);
            // The first goes on from the sum so far. The other two are summed from nothing: what came before them
            // is carried over them below.
            let (mut after_second, mut after_third) = (0, 0);
            let words = first.as_chunks::<8>().0.iter().zip(second.as_chunks::<8>().0).zip(third.as_chunks::<8>().0);
            for ((first, second), third) in words {
                #[cfg(test)]
                tests::STEPS.with(|steps| steps.set(steps.get() + 1));
                crc = word(crc, *first);
                after_second = word(after_second, *second);
                after_third = word(after_third, *third);
            }
            crc = carry.carried(carry.carried(crc) ^ after_second) ^ after_third;
            input = rest;
        }
    }
    let (eights, rest) = input.as_chunks::<8>();
    for eight in eights {
        #[cfg(test)]
        tests::STEPS.with(|steps| steps.set(steps.get() + 1));
        crc = word(crc, *eight);
    }
    for one in rest {
        #[cfg(test)]
        tests::STEPS.with(|steps| steps.set(steps.get() + 1));
        crc = byte(crc, *one);
    }
    !crc
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use hardwood_kernel::hash;

    use super::{Instruction, crc32c};

    /// The steps the instruction took for `sums`, each waiting for the one before.
    fn steps(sums: impl FnOnce()) -> u64 {
        let before = STEPS.with(Cell::get);
        sums();
        STEPS.with(Cell::get) - before
    }

    thread_local! {
        /// How many sums the instruction has taken on this thread, which is this test's: nothing a sum says
        /// tells which took it.
        pub(super) static TAKEN: Cell<u64> = const { Cell::new(0) };
        /// How many steps the instruction's sums have taken on this thread, each waiting for the one before: a
        /// step of three words at once is one, a word alone is one, and so is a byte.
        pub(super) static STEPS: Cell<u64> = const { Cell::new(0) };
    }

    /// Bytes that are the same on every run.
    fn bytes(seed: u64, len: usize) -> Vec<u8> {
        let mut state = seed;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 56) as u8
            })
            .collect()
    }

    /// RFC 3720, appendix B.4, and the check value every catalogue of CRCs gives for this one: held to what is
    /// published, and not only to the format's.
    #[test]
    fn the_crc_of_the_rfc_s_four_inputs_and_of_the_nine_digits_are_the_published_ones() {
        assert_eq!(crc32c(0, b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(0, &[0; 32]), 0x8A91_36AA);
        assert_eq!(crc32c(0, &[0xFF; 32]), 0x62A8_AB43);
        let mut up: Vec<u8> = (0..32).collect();
        assert_eq!(crc32c(0, &up), 0x46DD_794E);
        up.reverse();
        assert_eq!(crc32c(0, &up), 0x113F_DB5C);
        assert_eq!(crc32c(0, &[]), 0);
    }

    /// Every count of whole words with every count of bytes left over, to past three pages, begun from nothing
    /// and from a sum.
    #[test]
    fn it_is_the_format_s_at_every_length_to_three_pages() {
        let bytes = bytes(0xC2C, 3 * 4096 + 9);
        for len in 0..=bytes.len() {
            let input = &bytes[..len];
            assert_eq!(crc32c(0, input), hash::crc32c(0, input), "of {len} bytes");
            let before = len as u32 ^ 0x5EA1_ED00;
            assert_eq!(crc32c(before, input), hash::crc32c(before, input), "of {len} bytes after {before:#x}");
        }
    }

    /// From every place a first byte can lie in a word, and in the word after: the bytes go in as they lie, and
    /// not as the memory they lie in is aligned.
    #[test]
    fn it_is_the_format_s_from_every_place_in_a_word() {
        let bytes = bytes(0xA119, 4096 + 16 + 300);
        for from in 0..16 {
            for len in (0..300).chain([4096]) {
                let input = &bytes[from..from + len];
                assert_eq!(crc32c(0, input), hash::crc32c(0, input), "of {len} bytes from {from}");
            }
        }
    }

    /// A sum is carried on, as a page's is around the four bytes that carry it, and it may be carried from the
    /// format's into this one and back: they are one function.
    #[test]
    fn a_sum_carried_on_from_any_split_and_from_the_format_s_is_the_sum_of_the_whole() {
        let bytes = bytes(0x5EA1, 700);
        let whole = hash::crc32c(0, &bytes);
        for split in 0..=bytes.len() {
            let (first, rest) = bytes.split_at(split);
            assert_eq!(crc32c(crc32c(0, first), rest), whole, "split at {split}");
            assert_eq!(crc32c(hash::crc32c(0, first), rest), whole, "the format's carried on here, at {split}");
            assert_eq!(hash::crc32c(crc32c(0, first), rest), whole, "this one carried on there, at {split}");
        }
    }

    /// A page is summed three words at a step. The instruction answers three cycles after it is asked and a
    /// processor begins one every cycle, so a sum whose every word waits for the word before is three cycles a word
    /// with two in three of the processor idle. The 4,088 bytes after the four that carry a page's sum are three
    /// runs of 170 words and a word: 171 steps, and not 511. The four bytes before and the four of zeros in their
    /// place are a byte at a step.
    #[test]
    fn a_page_is_summed_three_words_at_a_step() {
        if Instruction::here().is_none() {
            return;
        }
        let page = bytes(0x9A6E, 4096);
        let mut sum = 0;
        let taken = steps(|| sum = crc32c(crc32c(crc32c(0, &page[..4]), &[0; 4]), &page[8..]));
        assert_eq!(sum, hash::crc32c(hash::crc32c(hash::crc32c(0, &page[..4]), &[0; 4]), &page[8..]));
        assert_eq!(taken, 4 + 4 + 170 + 1);
        // A page of 16 KiB: twelve runs and seven words.
        let page = bytes(0x9A6F, 16384);
        assert_eq!(steps(|| _ = crc32c(0, &page[8..])), 4 * 170 + 7);
        // Exactly three runs are three runs, of either length, and one byte fewer is not.
        assert_eq!(steps(|| _ = crc32c(0, &page[..3 * 1360])), 170);
        assert_eq!(steps(|| _ = crc32c(0, &page[..3 * 128])), 16);
        assert_eq!(steps(|| _ = crc32c(0, &page[..3 * 128 - 1])), 47 + 7);
    }

    /// Whatever is long enough to be three runs is taken three words at a step: an input's steps are a third of
    /// its words, and what three of the shortest run leave over, which is under 48 words and 7 bytes.
    #[test]
    fn every_length_is_summed_in_a_third_of_its_words_and_what_three_short_runs_leave() {
        if Instruction::here().is_none() {
            return;
        }
        let bytes = bytes(0x57E9, 3 * 4096 + 9);
        for len in 0..=bytes.len() {
            let taken = steps(|| _ = crc32c(0, &bytes[..len])) as usize;
            assert!(taken <= len / 24 + 47 + 7, "{len} bytes took {taken} steps");
        }
    }

    /// A processor that has the instruction is asked, and what it has takes every sum. Nothing a sum says tells
    /// which took it, so the instruction's are counted.
    #[test]
    fn the_instruction_takes_every_sum_wherever_the_processor_has_one() {
        #[cfg(target_arch = "aarch64")]
        let has = std::arch::is_aarch64_feature_detected!("crc");
        #[cfg(target_arch = "x86_64")]
        let has = std::arch::is_x86_feature_detected!("sse4.2");
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        let has = false;
        assert_eq!(Instruction::here().is_some(), has);
        // Every Apple processor of this kind has it, so there the question has one answer.
        #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
        assert!(has);

        let before = TAKEN.with(Cell::get);
        for input in [&b""[..], b"a", b"eight by", b"a word and more"] {
            assert_eq!(crc32c(7, input), hash::crc32c(7, input));
        }
        assert_eq!(TAKEN.with(Cell::get) - before, if has { 4 } else { 0 });
    }
    /// A file of the real system takes its sums by the instruction too: it is what the page store holds every page
    /// it reads to. The sum is the format's either way, so the instruction's are counted.
    #[test]
    fn a_file_s_sum_is_the_instruction_s_wherever_the_processor_has_one() {
        use hardwood_kernel::system::File as _;

        let path = std::env::temp_dir().join(format!("hardwood-sum-by-instruction-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path).expect("made");
        let handle = crate::Handle::of(file, false, true);
        let page = bytes(0xF11E, 4096);

        let before = TAKEN.with(Cell::get);
        assert_eq!(handle.crc32c(0, &page), hash::crc32c(0, &page));
        assert_eq!(handle.crc32c(7, &page[..9]), hash::crc32c(7, &page[..9]));
        assert_eq!(TAKEN.with(Cell::get) - before, if Instruction::here().is_some() { 2 } else { 0 });

        drop(handle);
        let _ = std::fs::remove_file(path);
    }
}
