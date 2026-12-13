//! Two builds of the door timed pair by pair, and what may be said of the two from the pairs.
//!
//! A piece that takes a few parts in a hundred off a flush is not seen by timing each build's row whole, one after
//! the other: on a hosted runner one build's row, run twice, differed from itself by 9 to 65% (run 49102882241,
//! `docs/track.md`). So each build is a process of its own with a database of its own, both are asked the same
//! things, and they take turns one thing at a time: a slow stretch of the machine then falls on both sides of a
//! pair, and what is read is the ratio of each pair, not of each side's median.
//!
//! What it cannot see is said where it is read (`bin/hardwood-measure/paired.rs`). This is the arithmetic.

/// One thing done by both builds, one straight after the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// How long build `a` took, in nanoseconds.
    pub a: u64,
    /// How long build `b` took.
    pub b: u64,
    /// Whether `a` was the one that ran first.
    pub a_first: bool,
}

/// What the pairs of a run say.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// How many pairs it is of.
    pub pairs: usize,
    /// The median of each pair's `b` over its `a`.
    pub median: f64,
    /// The same of the first half of the pairs and of the second, in the order they were run.
    pub halves: [f64; 2],
    /// The same of the pairs `a` ran first in. Not a number where there were none.
    pub a_first: f64,
    /// The same of the pairs `b` ran first in.
    pub b_first: f64,
    /// How far from the median two pairs in three lie.
    pub spread: f64,
    /// How many pairs' ratios are over 2 or under a half.
    pub beyond: usize,
    /// How much a pair's ratio says of the next one's: their correlation, 0 where every ratio is the same.
    pub follows: f64,
    /// The median of each [`BLOCK`] pairs, in the order run; a last block that is short is left out.
    pub blocks: Vec<f64>,
}

/// How many pairs a block is.
pub const BLOCK: usize = 20;

/// The spread of a pair's ratio that was written before any run: within 15% two times in three.
pub const SIGMA: f64 = 0.15;

/// Above this much of [`Reading::follows`], a pair is not taken to say nothing of the next, and the blocks are
/// what a build against itself is held by.
pub const FOLLOWS: f64 = 0.2;

/// How much wider the error of a median is than a mean's.
const OF_A_MEDIAN: f64 = 1.2533;

fn median(of: &[f64]) -> f64 {
    let mut sorted = of.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => f64::NAN,
        count if count % 2 == 1 => sorted[count / 2],
        count => f64::midpoint(sorted[count / 2 - 1], sorted[count / 2]),
    }
}

/// The value `share` of the way through `of` in order, between the two it falls between.
fn within(of: &[f64], share: f64) -> f64 {
    let mut sorted = of.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = share * (sorted.len() - 1) as f64;
    let (under, over) = (at.floor() as usize, at.ceil() as usize);
    sorted[under] + (sorted[over] - sorted[under]) * (at - under as f64)
}

/// Read the pairs. A pair one side of which took no time has no ratio and is left out; with none left there is
/// nothing to read.
#[must_use]
pub fn read(pairs: &[Pair]) -> Option<Reading> {
    let kept: Vec<Pair> = pairs.iter().copied().filter(|pair| pair.a > 0 && pair.b > 0).collect();
    if kept.is_empty() {
        return None;
    }
    let ratio = |pair: &Pair| pair.b as f64 / pair.a as f64;
    let ratios: Vec<f64> = kept.iter().map(ratio).collect();
    let middle = median(&ratios);
    let order = |first: bool| -> Vec<f64> { kept.iter().filter(|pair| pair.a_first == first).map(ratio).collect() };
    let from: Vec<f64> = ratios.iter().map(|ratio| (ratio - middle).abs()).collect();
    let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
    let spread_of_all: f64 = ratios.iter().map(|ratio| (ratio - mean).powi(2)).sum();
    let with_the_next: f64 = ratios.windows(2).map(|two| (two[0] - mean) * (two[1] - mean)).sum();
    Some(Reading {
        pairs: kept.len(),
        median: middle,
        halves: [median(&ratios[..ratios.len() / 2]), median(&ratios[ratios.len() / 2..])],
        a_first: median(&order(true)),
        b_first: median(&order(false)),
        spread: within(&from, 0.6827),
        beyond: ratios.iter().filter(|ratio| **ratio > 2.0 || **ratio < 0.5).count(),
        follows: if spread_of_all > 0.0 { with_the_next / spread_of_all } else { 0.0 },
        blocks: ratios.as_chunks::<BLOCK>().0.iter().map(|block| median(block)).collect(),
    })
}

/// Three errors of the median of `count` pairs, at the spread that was written.
fn limit(count: usize) -> f64 {
    3.0 * OF_A_MEDIAN * SIGMA / (count as f64).sqrt()
}

/// Where a build read against itself is not as near to one as was written before any run: nothing where it is.
///
/// Its median is held within three errors of one, each half within three of a half's, and its two orders within
/// three of a half's of each other, an error being that of a median of as many pairs at [`SIGMA`]. Where a pair
/// says more than [`FOLLOWS`] of the next, pairs are not that many readings, and the median is held instead within
/// three errors of the blocks' own: of the median of as many blocks, spread as these are.
#[must_use]
pub fn gate(itself: &Reading) -> Vec<String> {
    let mut failed = Vec::new();
    let half = limit(itself.pairs / 2);
    if itself.follows > FOLLOWS && itself.blocks.len() > 1 {
        let count = itself.blocks.len() as f64;
        let mean = itself.blocks.iter().sum::<f64>() / count;
        let spread = (itself.blocks.iter().map(|block| (block - mean).powi(2)).sum::<f64>() / (count - 1.0)).sqrt();
        let limit = 3.0 * OF_A_MEDIAN * spread / count.sqrt();
        let of_blocks = median(&itself.blocks);
        if (of_blocks - 1.0).abs() > limit {
            failed.push(format!(
                "a pair says {:.2} of the next, and the median of {} blocks is {of_blocks:.4}, over {limit:.4} from 1",
                itself.follows,
                itself.blocks.len()
            ));
        }
        return failed;
    }
    let limit = limit(itself.pairs);
    if (itself.median - 1.0).abs() > limit {
        failed.push(format!("the median is {:.4}, over {limit:.4} from 1", itself.median));
    }
    for (which, of_half) in itself.halves.iter().enumerate() {
        if (of_half - 1.0).abs() > half {
            failed.push(format!("half {} is {of_half:.4}, over {half:.4} from 1", which + 1));
        }
    }
    if (itself.a_first - itself.b_first).abs() > half {
        failed.push(format!("the orders are {:.4} and {:.4}, over {half:.4} apart", itself.a_first, itself.b_first));
    }
    failed
}

/// By how much `median` lies outside everything builds read against themselves gave, their medians and their
/// halves: under them as less than nothing, over them as more. Nothing where it lies among them, or where no
/// build was read against itself.
#[must_use]
pub fn clears(floor: &[Reading], median: f64) -> Option<f64> {
    let all = || floor.iter().flat_map(|reading| [reading.median, reading.halves[0], reading.halves[1]]);
    let (least, most) = (all().reduce(f64::min)?, all().reduce(f64::max)?);
    if median < least {
        Some(median - least)
    } else if median > most {
        Some(median - most)
    } else {
        None
    }
}
