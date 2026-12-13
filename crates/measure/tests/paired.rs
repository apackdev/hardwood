//! What is said of two builds timed pair by pair: the median of each pair's ratio, its halves, its two orders, how
//! far a pair's ratio lies from the median, how much one pair's ratio says of the next, and whether a build read
//! against itself is as near to one as was written before any run.

use hardwood_measure::paired::{BLOCK, Pair, Reading, SIGMA, clears, gate, read};

/// Pairs of the given ratios, `b` over `a`, alternating which side ran first from `a` first.
fn pairs(ratios: &[f64]) -> Vec<Pair> {
    ratios
        .iter()
        .enumerate()
        .map(|(at, ratio)| Pair { a: 1_000_000, b: (1_000_000.0 * ratio).round() as u64, a_first: at % 2 == 0 })
        .collect()
}

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

#[test]
fn the_median_is_of_each_pair_s_ratio_and_not_of_each_side_s_times() {
    // Side a: 1, 10, 100. Side b: 2, 20, 50. The sides' medians are 10 and 20, a ratio of 2; the pairs' ratios are
    // 2, 2 and 0.5.
    let taken = [(1, 2), (10, 20), (100, 50), (7, 14), (3, 3)];
    let pairs: Vec<Pair> = taken.iter().map(|&(a, b)| Pair { a, b, a_first: true }).collect();
    let reading = read(&pairs).expect("there are pairs");
    assert!(near(reading.median, 2.0), "{reading:?}");
    assert_eq!(reading.pairs, 5);
}

#[test]
fn a_median_of_an_even_count_is_the_mean_of_the_two_in_the_middle() {
    let reading = read(&pairs(&[1.0, 1.2, 1.4, 3.0])).expect("there are pairs");
    assert!(near(reading.median, 1.3), "{reading:?}");
}

#[test]
fn no_pairs_are_read_as_nothing_and_a_side_that_took_no_time_is_left_out() {
    assert_eq!(read(&[]), None);
    assert_eq!(read(&[Pair { a: 0, b: 5, a_first: true }]), None);
    let reading = read(&[Pair { a: 0, b: 5, a_first: true }, Pair { a: 4, b: 6, a_first: false }]).expect("one is");
    assert_eq!(reading.pairs, 1);
    assert!(near(reading.median, 1.5), "{reading:?}");
}

#[test]
fn the_halves_are_the_first_pairs_and_the_last_in_the_order_run() {
    let reading = read(&pairs(&[1.0, 1.1, 1.2, 2.0, 2.1, 2.2])).expect("there are pairs");
    assert!(near(reading.halves[0], 1.1) && near(reading.halves[1], 2.1), "{reading:?}");
    // An odd count: the middle pair is the second half's.
    let reading = read(&pairs(&[1.0, 1.2, 5.0, 2.0, 2.2])).expect("there are pairs");
    assert!(near(reading.halves[0], 1.1) && near(reading.halves[1], 2.2), "{reading:?}");
}

#[test]
fn each_order_is_read_apart() {
    // `a` first at the even places.
    let reading = read(&pairs(&[1.0, 2.0, 1.2, 2.2, 1.4, 2.4])).expect("there are pairs");
    assert!(near(reading.a_first, 1.2) && near(reading.b_first, 2.2), "{reading:?}");
    // One order only: the other has no median, and is not a number.
    let one: Vec<Pair> = pairs(&[1.0, 1.5]).into_iter().map(|pair| Pair { a_first: true, ..pair }).collect();
    let reading = read(&one).expect("there are pairs");
    assert!(near(reading.a_first, 1.25) && reading.b_first.is_nan(), "{reading:?}");
}

#[test]
fn the_spread_is_how_far_from_the_median_two_pairs_in_three_lie() {
    // Eleven ratios about 1: their distances from it are 0, .01, .01, .02, .02, .03, .03, .04, .04, .5, .5, and
    // 68.27% of the way through them in order is between the seventh and the eighth: .03 and 0.827 of .01.
    let ratios = [1.0, 0.99, 1.01, 0.98, 1.02, 0.97, 1.03, 0.96, 1.04, 0.5, 1.5];
    let reading = read(&pairs(&ratios)).expect("there are pairs");
    assert!(near(reading.median, 1.0), "{reading:?}");
    assert!((reading.spread - 0.03827).abs() < 1e-6, "{reading:?}");
    assert_eq!(reading.beyond, 0);
}

#[test]
fn a_pair_whose_ratio_is_over_two_or_under_a_half_is_counted() {
    let reading = read(&pairs(&[1.0, 2.0, 2.01, 0.5, 0.49, 1.0, 9.0])).expect("there are pairs");
    assert_eq!(reading.beyond, 3, "{reading:?}");
}

#[test]
fn how_much_a_pair_s_ratio_says_of_the_next_is_read() {
    // Slow stretches: each ratio like the one before.
    let stretches: Vec<f64> = (0..200).map(|at| if (at / 20) % 2 == 0 { 1.2 } else { 0.8 }).collect();
    let reading = read(&pairs(&stretches)).expect("there are pairs");
    assert!(reading.follows > 0.85, "{reading:?}");
    // Each ratio unlike the one before.
    let unlike: Vec<f64> = (0..200).map(|at| if at % 2 == 0 { 1.2 } else { 0.8 }).collect();
    let reading = read(&pairs(&unlike)).expect("there are pairs");
    assert!(reading.follows < -0.95, "{reading:?}");
    // All the same: nothing follows from nothing, and it is said as none.
    let reading = read(&pairs(&[1.0; 50])).expect("there are pairs");
    assert!(near(reading.follows, 0.0), "{reading:?}");
}

#[test]
fn blocks_are_of_twenty_pairs_in_the_order_run_and_a_short_last_one_is_left_out() {
    assert_eq!(BLOCK, 20);
    let ratios: Vec<f64> = (0..45).map(|at| 1.0 + f64::from(at / 20)).collect();
    let reading = read(&pairs(&ratios)).expect("there are pairs");
    assert_eq!(reading.blocks.len(), 2, "{reading:?}");
    assert!(near(reading.blocks[0], 1.0) && near(reading.blocks[1], 2.0), "{reading:?}");
}

/// A reading of a build against itself as it was written it would be: `count` pairs with the median and the rest
/// as given.
fn reading(count: usize, median: f64, halves: [f64; 2], orders: [f64; 2], follows: f64) -> Reading {
    Reading {
        pairs: count,
        median,
        halves,
        a_first: orders[0],
        b_first: orders[1],
        spread: SIGMA,
        beyond: 0,
        follows,
        blocks: vec![median; count / BLOCK],
    }
}

#[test]
fn a_build_against_itself_is_held_to_three_errors_of_what_was_written() {
    // 940 pairs at a spread of 0.15: a median's error is 1.2533 * 0.15 / sqrt(940), 0.61%, and a half's 0.87%.
    let limit = 3.0 * 1.2533 * SIGMA / 940_f64.sqrt();
    let half = 3.0 * 1.2533 * SIGMA / 470_f64.sqrt();
    assert!((limit - 0.0184).abs() < 0.0001 && (half - 0.0260).abs() < 0.0001);
    let held = reading(940, 1.0 + limit - 0.0001, [1.0 - half + 0.0001, 1.0], [1.0, 1.0 + half - 0.0002], 0.0);
    assert_eq!(gate(&held), Vec::<String>::new());
    // The median past it.
    assert_eq!(gate(&reading(940, 1.0 + limit + 0.0001, [1.0, 1.0], [1.0, 1.0], 0.0)).len(), 1);
    assert_eq!(gate(&reading(940, 1.0 - limit - 0.0001, [1.0, 1.0], [1.0, 1.0], 0.0)).len(), 1);
    // A half past it, either one, either way.
    assert_eq!(gate(&reading(940, 1.0, [1.0 + half + 0.0001, 1.0], [1.0, 1.0], 0.0)).len(), 1);
    assert_eq!(gate(&reading(940, 1.0, [1.0, 1.0 - half - 0.0001], [1.0, 1.0], 0.0)).len(), 1);
    // The two orders further apart than it, though each is within it of one.
    assert_eq!(gate(&reading(940, 1.0, [1.0, 1.0], [1.0 - 0.014, 1.0 + 0.014], 0.0)).len(), 1);
    assert_eq!(gate(&reading(940, 1.0, [1.0, 1.0], [1.0 - 0.012, 1.0 + 0.012], 0.0)), Vec::<String>::new());
    // Fewer pairs are held more loosely: 32 at ten percent.
    assert_eq!(gate(&reading(32, 1.09, [1.0, 1.0], [1.0, 1.0], 0.0)), Vec::<String>::new());
    assert_eq!(gate(&reading(32, 1.11, [1.0, 1.0], [1.0, 1.0], 0.0)).len(), 1);
}

#[test]
fn where_a_pair_says_much_of_the_next_the_blocks_are_what_is_held() {
    // A median within what was written for 940 pairs, 1.84%, and past three errors of its blocks' own, which lie
    // within 0.002 of it.
    let mut tight = reading(940, 1.015, [1.015, 1.015], [1.015, 1.015], 0.5);
    tight.blocks = (0..47).map(|at| 1.015 + if at % 2 == 0 { 0.002 } else { -0.002 }).collect();
    assert_eq!(gate(&reading(940, 1.015, [1.015, 1.015], [1.015, 1.015], 0.0)), Vec::<String>::new());
    assert_eq!(gate(&tight).len(), 1, "{:?}", gate(&tight));
    // The blocks' error is of their median, the spread of one block over the root of how many: 0.004 from one is
    // past three of it, and within three of one block's spread. And under one is held as over.
    for about in [1.004, 0.985] {
        let mut blocked = reading(940, about, [about, about], [about, about], 0.5);
        blocked.blocks = (0..47).map(|at| about + if at % 2 == 0 { 0.002 } else { -0.002 }).collect();
        assert_eq!(gate(&blocked).len(), 1, "{about}: {:?}", gate(&blocked));
    }
    // And one the pairs' limit refuses that the blocks, spread wide, do not.
    let mut wide = reading(940, 1.03, [1.03, 1.03], [1.03, 1.03], 0.5);
    wide.blocks = (0..47).map(|at| 1.03 + [0.2, -0.2, 0.0][at % 3]).collect();
    assert_eq!(gate(&wide), Vec::<String>::new());
    // At 0.2 and under, the pairs are what is held.
    wide.follows = 0.2;
    assert_eq!(gate(&wide).len(), 3, "{:?}", gate(&wide));
}

#[test]
fn a_build_is_read_as_another_only_past_everything_a_build_against_itself_read() {
    let floor =
        [reading(940, 0.995, [0.99, 1.0], [1.0, 1.0], 0.0), reading(940, 1.004, [1.001, 1.012], [1.0, 1.0], 0.0)];
    // The floor is 0.99 to 1.012: the medians and the halves of each.
    assert_eq!(clears(&floor, 1.0), None);
    assert_eq!(clears(&floor, 0.99), None);
    assert_eq!(clears(&floor, 1.012), None);
    let under = clears(&floor, 0.96).expect("it is under the floor");
    assert!(near(under, -0.03), "{under}");
    let over = clears(&floor, 1.05).expect("it is over the floor");
    assert!(near(over, 0.038), "{over}");
    // A median is of the floor as a half is, where it is the least or the most.
    let by_medians =
        [reading(940, 0.98, [0.99, 1.0], [1.0, 1.0], 0.0), reading(940, 1.02, [1.0, 1.01], [1.0, 1.0], 0.0)];
    assert_eq!(clears(&by_medians, 0.985), None);
    assert_eq!(clears(&by_medians, 1.015), None);
    // With no floor read, nothing clears it.
    assert_eq!(clears(&[], 0.5), None);
}
