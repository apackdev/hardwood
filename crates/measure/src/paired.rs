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
    /// The same of the pairs `a` ran first in alone, and of those `b` ran first in.
    pub order_blocks: [Vec<f64>; 2],
    /// How many pairs are in the lesser order, which is no more than are in a half.
    pub least: usize,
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

fn blocks(ratios: &[f64]) -> Vec<f64> {
    ratios.as_chunks::<BLOCK>().0.iter().map(|block| median(block)).collect()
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
        // Ratios all the same spread by nothing but the rounding of their mean, which is not a spread to divide by.
        follows: if spread_of_all > f64::EPSILON * mean * mean * ratios.len() as f64 {
            with_the_next / spread_of_all
        } else {
            0.0
        },
        blocks: blocks(&ratios),
        order_blocks: [blocks(&order(true)), blocks(&order(false))],
        least: order(true).len().min(order(false).len()),
    })
}

/// The fewest pairs an order, and so a half, is read from: of fewer, a median says too little to hold anything by.
pub const LEAST: usize = 10;

/// Three errors of the median of `count` pairs, at the spread that was written.
fn limit(count: usize) -> f64 {
    3.0 * OF_A_MEDIAN * SIGMA / (count as f64).sqrt()
}

/// How many values there are, and how they spread about their mean.
fn spread(of: &[f64]) -> (f64, f64) {
    let count = of.len() as f64;
    let mean = of.iter().sum::<f64>() / count;
    (count, (of.iter().map(|one| (one - mean).powi(2)).sum::<f64>() / (count - 1.0)).sqrt())
}

/// Where `value` is not within `limit` of `of`, said as `what`. What is not a number is not within anything.
fn held(failed: &mut Vec<String>, what: &str, value: f64, of: f64, limit: f64) {
    if (value - of).abs().partial_cmp(&limit).is_none_or(|than| than == core::cmp::Ordering::Greater) {
        failed.push(format!("{what} is {value:.4}, over {limit:.4} from {of:.4}"));
    }
}

/// Where a reading is not steady in itself, and with `to_one` not as near to one either.
fn unsteady(reading: &Reading, to_one: bool) -> Vec<String> {
    let mut failed = Vec::new();
    if reading.least < LEAST {
        failed.push(format!("its lesser order is of {} pairs, and each is read from {LEAST} at least", reading.least));
        return failed;
    }
    if reading.follows > FOLLOWS {
        // A pair says much of the next: pairs are not that many readings, and the blocks are held, by their own
        // spread.
        let [first, second] = &reading.order_blocks;
        let halves = reading.blocks.split_at(reading.blocks.len() / 2);
        if halves.0.len() < 2 || first.len() < 2 || second.len() < 2 {
            failed.push(format!(
                "a pair says {:.2} of the next, and there are too few blocks to hold it by: {} in all, {} and {} of \
                 the orders",
                reading.follows,
                reading.blocks.len(),
                first.len(),
                second.len()
            ));
            return failed;
        }
        let (count, of_all) = spread(&reading.blocks);
        let error = |of: f64, count: f64| 3.0 * OF_A_MEDIAN * of / count.sqrt();
        let said = format!("a pair says {:.2} of the next, and by blocks ", reading.follows);
        let (early, late) = (median(halves.0), median(halves.1));
        // Each half by its own spread: a half that lies apart from the other would widen the spread of all.
        let ((earlies, of_early), (lates, of_late)) = (spread(halves.0), spread(halves.1));
        if to_one {
            held(&mut failed, &format!("{said}the median"), median(&reading.blocks), 1.0, error(of_all, count));
            held(&mut failed, &format!("{said}half 1"), early, 1.0, error(of_early, earlies));
            held(&mut failed, &format!("{said}half 2"), late, 1.0, error(of_late, lates));
        } else {
            let apart = 3.0 * OF_A_MEDIAN * (of_early.powi(2) / earlies + of_late.powi(2) / lates).sqrt();
            held(&mut failed, &format!("{said}half 2"), late, early, apart);
        }
        let ((firsts, of_first), (seconds, of_second)) = (spread(first), spread(second));
        let apart = 3.0 * OF_A_MEDIAN * (of_first.powi(2) / firsts + of_second.powi(2) / seconds).sqrt();
        held(&mut failed, &format!("{said}the order b first"), median(second), median(first), apart);
        return failed;
    }
    let half = limit(reading.pairs / 2);
    // Two medians' difference has the error of both: the root of two of one's.
    let apart = half * core::f64::consts::SQRT_2;
    if to_one {
        held(&mut failed, "the median", reading.median, 1.0, limit(reading.pairs));
        held(&mut failed, "half 1", reading.halves[0], 1.0, half);
        held(&mut failed, "half 2", reading.halves[1], 1.0, half);
    } else {
        held(&mut failed, "half 2", reading.halves[1], reading.halves[0], apart);
    }
    held(&mut failed, "the order b first", reading.b_first, reading.a_first, apart);
    failed
}

/// Where a build read against itself is not as near to one as was written before any run: nothing where it is.
///
/// Its median is held within three errors of one, each half within three of a half's, and its two orders within
/// three errors of each other, the error of two halves' difference, the root of two of a half's, an error being that of a median of as many pairs at [`SIGMA`]. Where a pair
/// says more than [`FOLLOWS`] of the next, pairs are not that many readings, and the same are held by blocks: the
/// median of the blocks and of each half's within three errors of one, an error being those blocks' own spread
/// over the root of how many; and the medians of each order's own blocks within three errors of each other. An
/// order of fewer than [`LEAST`] pairs is refused, and so is anything that is not a number.
#[must_use]
pub fn gate(itself: &Reading) -> Vec<String> {
    unsteady(itself, true)
}

/// The error of a reading's median: that of a median of as many pairs, spread as these are or as was written
/// ([`SIGMA`]), whichever is wider; or, where a pair says more than [`FOLLOWS`] of the next, that of the median of
/// its blocks by their own spread.
fn error(reading: &Reading) -> f64 {
    if reading.follows > FOLLOWS && reading.blocks.len() > 1 {
        let (count, of_blocks) = spread(&reading.blocks);
        OF_A_MEDIAN * of_blocks / count.sqrt()
    } else {
        OF_A_MEDIAN * reading.spread.max(SIGMA) / (reading.pairs as f64).sqrt()
    }
}

/// By how much one build against another is past what a build against itself tells it from: its median further from
/// each floor's than three errors of the difference of the two, the root of the sum of the squares of each one's
/// error. Under the floors as less than nothing and over them as more, by how far past the nearest such limit; and
/// nothing where it is within three errors of any floor.
///
/// Lying outside what the floors' medians and halves span is no test: a build that is the same build lies outside
/// one floor's three values six times in ten, its own median being as wide as theirs.
///
/// # Errors
/// Why the reading is not taken, which is said and nothing else: there is no floor; a floor fails its [`gate`];
/// or `against` is not steady, its halves, or its orders, further from each other than a build against itself is
/// held to. Its halves may be far from one by what the build changed, and not far from each other: where they
/// are, the pairs were not warm.
pub fn taken(floor: &[Reading], against: &Reading) -> Result<Option<f64>, Vec<String>> {
    let mut refused: Vec<String> = Vec::new();
    for (nth, itself) in floor.iter().enumerate() {
        refused.extend(gate(itself).into_iter().map(|failing| format!("floor {}: {failing}", nth + 1)));
    }
    refused.extend(unsteady(against, false).into_iter().map(|failing| format!("a against b: {failing}")));
    if floor.is_empty() {
        refused.push("no build was read against itself".to_string());
    }
    if !refused.is_empty() {
        return Err(refused);
    }
    // How far past each floor's limit, as the difference is signed: nothing where it is within one.
    let past = floor.iter().map(|itself| {
        let limit = 3.0 * (error(itself).powi(2) + error(against).powi(2)).sqrt();
        let apart = against.median - itself.median;
        (apart.abs() > limit).then(|| apart - limit.copysign(apart))
    });
    // Past every floor's, by the nearest. What is past them all is on one side of them all: to be over one and
    // under another it would lie more than both limits from the two, and floors that pass their gate are no further
    // apart than three of each one's own error, which is less than the two limits together, each being of that
    // floor's error and this reading's.
    let past: Option<Vec<f64>> = past.collect();
    Ok(past.and_then(|past| past.into_iter().reduce(|least, by| if by.abs() < least.abs() { by } else { least })))
}
