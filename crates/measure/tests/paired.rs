//! What is said of two builds timed pair by pair: the median of each pair's ratio, its halves, its two orders, how
//! far a pair's ratio lies from the median, how much one pair's ratio says of the next, and whether a build read
//! against itself is as near to one as was written before any run.

use hardwood_measure::paired::{BLOCK, LEAST, Pair, Reading, SIGMA, gate, read, taken};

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
    // And all the same at a ratio whose sum is not exact, which leaves a spread of rounding alone.
    let reading = read(&pairs(&[0.99; 60])).expect("there are pairs");
    assert!(near(reading.follows, 0.0), "{reading:?}");
}

#[test]
fn blocks_are_of_twenty_pairs_in_the_order_run_and_a_short_last_one_is_left_out() {
    assert_eq!(BLOCK, 20);
    let ratios: Vec<f64> = (0..45).map(|at| 1.0 + f64::from(at / 20)).collect();
    let reading = read(&pairs(&ratios)).expect("there are pairs");
    assert_eq!(reading.blocks.len(), 2, "{reading:?}");
    assert!(near(reading.blocks[0], 1.0) && near(reading.blocks[1], 2.0), "{reading:?}");
    // Each order's blocks are of its own pairs: `a` first at the even places, at 1, and `b` first at 3.
    let ratios: Vec<f64> = (0..90).map(|at| if at % 2 == 0 { 1.0 } else { 3.0 }).collect();
    let reading = read(&pairs(&ratios)).expect("there are pairs");
    assert_eq!(reading.order_blocks, [vec![1.0, 1.0], vec![3.0, 3.0]], "{reading:?}");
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
        order_blocks: [vec![orders[0]; count / 2 / BLOCK], vec![orders[1]; count / 2 / BLOCK]],
        least: count / 2,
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
    // The two orders are held to each other by the error of a difference of two medians, the root of two of a
    // half's: 3.68%. One median's, 2.60%, would refuse three steady runs in a hundred for each such difference.
    assert!((half * 2_f64.sqrt() - 0.0368).abs() < 0.0001);
    assert_eq!(gate(&reading(940, 1.0, [1.0, 1.0], [1.0 - 0.019, 1.0 + 0.019], 0.0)).len(), 1);
    assert_eq!(gate(&reading(940, 1.0, [1.0, 1.0], [1.0 - 0.018, 1.0 + 0.018], 0.0)), Vec::<String>::new());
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
    // The median and each half, each past its own.
    assert_eq!(gate(&tight).len(), 3, "{:?}", gate(&tight));
    // The blocks' error is of their median, the spread of one block over the root of how many: 0.004 from one is
    // past three of it, and within three of one block's spread. And under one is held as over.
    for about in [1.004, 0.985] {
        let mut blocked = reading(940, about, [about, about], [about, about], 0.5);
        blocked.blocks = (0..47).map(|at| about + if at % 2 == 0 { 0.002 } else { -0.002 }).collect();
        assert_eq!(gate(&blocked).len(), 3, "{about}: {:?}", gate(&blocked));
        assert!(gate(&blocked)[0].contains("by blocks the median"), "{about}: {:?}", gate(&blocked));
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
fn a_build_is_read_as_another_only_past_three_errors_of_the_difference_from_each_floor() {
    // 940 pairs each at a spread of 0.15: an error of 0.00613 each, and three of the difference of two 0.02601.
    let limit = 3.0 * 2_f64.sqrt() * 1.2533 * SIGMA / 940_f64.sqrt();
    assert!((limit - 0.02601).abs() < 0.00001);
    let floor =
        [reading(940, 0.995, [0.99, 1.0], [1.0, 1.0], 0.0), reading(940, 1.004, [1.001, 1.012], [1.0, 1.0], 0.0)];
    let b = |median: f64| reading(940, median, [median, median], [median, median], 0.0);
    // Outside everything the floors read, their medians and halves, and within three errors: not another build.
    assert_eq!(taken(&floor, &b(1.0)), Ok(None));
    assert_eq!(taken(&floor, &b(0.985)), Ok(None));
    assert_eq!(taken(&floor, &b(1.02)), Ok(None));
    // Past the nearer floor's limit, and by how much past that.
    let under = taken(&floor, &b(0.96)).expect("it is taken").expect("it is under the floors");
    assert!(near(under, 0.96 - 0.995 + limit), "{under}");
    let over = taken(&floor, &b(1.05)).expect("it is taken").expect("it is over the floors");
    assert!(near(over, 1.05 - 1.004 - limit), "{over}");
    // Just within the nearer floor's limit and just past it.
    assert_eq!(taken(&floor, &b(0.995 - limit + 0.0001)), Ok(None));
    assert!(taken(&floor, &b(0.995 - limit - 0.0001)).expect("it is taken").is_some());
    // With no floor read, nothing is taken.
    assert_eq!(taken(&[], &b(0.5)).expect_err("there is no floor").len(), 1);
    // A reading spread wider than was written is told by its own spread: at 0.30 the limit is as wide again.
    let mut wide = b(0.96);
    wide.spread = 0.30;
    assert_eq!(taken(&floor[..1], &wide), Ok(None));
    assert!(taken(&floor[..1], &b(0.96)).expect("it is taken").is_some());
    // One spread narrower than was written is still told by what was written.
    let mut narrow = b(0.975);
    narrow.spread = 0.01;
    assert_eq!(taken(&floor[..1], &narrow), Ok(None));
    // Where a pair says much of the next, a reading is told by its blocks' spread: 47 blocks within 0.002 of 0.98
    // have an error of 0.0004, and the floor's 0.0061 is then nearly all of the difference's, the limit 0.0184.
    let mut blocked = b(0.975);
    blocked.follows = 0.5;
    blocked.blocks = (0..47).map(|at| 0.975 + [0.002, -0.002, 0.0][at % 3]).collect();
    blocked.order_blocks = [blocked.blocks[..23].to_vec(), blocked.blocks[..23].to_vec()];
    let by = taken(&floor[..1], &blocked).expect("it is taken").expect("it is told by its blocks");
    assert!((by - (0.975 - 0.995 + 0.0184)).abs() < 0.0001, "{by}");
    // And fewer pairs are told by fewer: 32 of each, the limit 14%.
    let few = |median: f64| reading(32, median, [median, median], [median, median], 0.0);
    assert_eq!(taken(&[few(1.0)], &few(0.87)), Ok(None));
    assert!(taken(&[few(1.0)], &few(0.85)).expect("it is taken").is_some());
}

/// Ratios about `about`, spread by 0.15 as the sum of twelve draws spreads, from a seed.
fn drawn(seed: u64, about: f64, count: usize) -> Vec<Pair> {
    let mut state = seed;
    let mut draw = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 11) as f64 / (1_u64 << 53) as f64
    };
    let ratios: Vec<f64> = (0..count).map(|_| about + 0.15 * ((0..12).map(|_| draw()).sum::<f64>() - 6.0)).collect();
    pairs(&ratios)
}

#[test]
fn the_same_build_drawn_again_is_within_and_one_four_in_a_hundred_faster_clears() {
    // The reviewer's case: a floor and a build drawn from one distribution are not told apart, over many seeds, where
    // lying outside the floor's median and halves told six in ten of them apart.
    let (mut cleared, mut outside) = (0, 0);
    for seed in 0..200 {
        let floor = read(&drawn(seed * 2 + 1, 1.0, 940)).expect("there are pairs");
        let same = read(&drawn(seed * 2 + 2, 1.0, 940)).expect("there are pairs");
        let span = [floor.median, floor.halves[0], floor.halves[1]];
        outside += usize::from(span.iter().all(|of| same.median < *of) || span.iter().all(|of| same.median > *of));
        cleared += usize::from(matches!(taken(std::slice::from_ref(&floor), &same), Ok(Some(_))));
    }
    assert!(outside > 80, "{outside} of 200 outside the floor's span");
    assert!(cleared <= 2, "{cleared} of 200 the same build read as another");
    // And one faster by four in a hundred is told, at one seed and over them: the limit is 2.6, and three in a
    // hundred is told seven times in ten.
    let floor = read(&drawn(1, 1.0, 940)).expect("there are pairs");
    let faster = read(&drawn(2, 0.96, 940)).expect("there are pairs");
    assert!(matches!(taken(std::slice::from_ref(&floor), &faster), Ok(Some(by)) if by < 0.0));
    let told = (0..200).filter(|seed| {
        let floor = read(&drawn(seed * 2 + 1, 1.0, 940)).expect("there are pairs");
        let faster = read(&drawn(seed * 2 + 2, 0.96, 940)).expect("there are pairs");
        matches!(taken(std::slice::from_ref(&floor), &faster), Ok(Some(by)) if by < 0.0)
    });
    assert!(told.count() > 150);
}

#[test]
fn nothing_is_read_past_a_floor_that_is_not_as_written() {
    // The reviewer's input: a build against itself at 1.06 throughout, and another at 0.90.
    let two = [Pair { a: 1_000, b: 1_060, a_first: true }, Pair { a: 1_000, b: 1_060, a_first: false }];
    let floor = read(&two.repeat(470)).expect("there are pairs");
    assert!(!gate(&floor).is_empty());
    let good = reading(940, 1.0, [1.0, 1.0], [1.0, 1.0], 0.0);
    let b = reading(940, 0.9, [0.9, 0.9], [0.9, 0.9], 0.0);
    let why = taken(&[good.clone(), floor], &b).expect_err("a floor failed");
    assert!(why.iter().all(|failing| failing.starts_with("floor 2: ")) && !why.is_empty(), "{why:?}");
    assert_eq!(taken(&[good], &b).map(|by| by.is_some()), Ok(true));
}

#[test]
fn a_build_whose_halves_or_orders_are_far_from_each_other_is_not_read() {
    let floor = [reading(940, 1.0, [1.0, 1.0], [1.0, 1.0], 0.0)];
    // The reviewer's input: b at 0.90 for its first 470 pairs and at 1.00 for the rest.
    let cold: Vec<Pair> = (0..940_u64)
        .map(|at| Pair { a: 1_000, b: if at < 470 { 900 } else { 1_000 } + at % 3, a_first: at % 2 == 0 })
        .collect();
    let why = taken(&floor, &read(&cold).expect("there are pairs")).expect_err("its halves are far apart");
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].starts_with("a against b: ") && why[0].contains("half 2 is 1.00"), "{why:?}");
    // Far from one by what the build changed, and near each other, is read: the limit is of a difference, 3.68%.
    assert!(taken(&floor, &reading(940, 0.9, [0.885, 0.915], [0.9, 0.9], 0.0)).is_ok());
    assert!(taken(&floor, &reading(940, 0.9, [0.882, 0.918], [0.9, 0.9], 0.0)).is_ok());
    assert!(taken(&floor, &reading(940, 0.9, [0.881, 0.919], [0.9, 0.9], 0.0)).is_err());
    // And its orders likewise.
    assert!(taken(&floor, &reading(940, 0.9, [0.9, 0.9], [0.918, 0.882], 0.0)).is_ok());
    assert!(taken(&floor, &reading(940, 0.9, [0.9, 0.9], [0.919, 0.881], 0.0)).is_err());
}

#[test]
fn what_is_not_a_number_and_what_is_read_from_too_few_is_refused() {
    // The reviewer's input: every pair with `a` first, so nothing is known of the other order.
    let one_order = read(&vec![Pair { a: 1_000, b: 1_000, a_first: true }; 940]).expect("there are pairs");
    assert!(one_order.b_first.is_nan());
    assert_eq!(gate(&one_order).len(), 1, "{:?}", gate(&one_order));
    // One pair, and a pair of each order: a half of none and of one.
    assert_eq!(gate(&read(&pairs(&[1.0])).expect("there is one")).len(), 1);
    assert_eq!(gate(&read(&pairs(&[1.0, 1.0])).expect("there are two")).len(), 1);
    // Ten of each order is the least: twenty pairs are read, and nineteen are not.
    assert_eq!(LEAST, 10);
    assert_eq!(gate(&read(&pairs(&[1.0; 20])).expect("there are pairs")), Vec::<String>::new());
    assert_eq!(gate(&read(&pairs(&[1.0; 19])).expect("there are pairs")).len(), 1);
    // It is the lesser order that is counted: thirty pairs with `a` first and five with `b`.
    let lopsided: Vec<Pair> = (0..35).map(|at| Pair { a: 1_000, b: 1_000, a_first: at >= 5 }).collect();
    let lopsided = read(&lopsided).expect("there are pairs");
    assert_eq!(lopsided.least, 5);
    assert_eq!(gate(&lopsided).len(), 1, "{:?}", gate(&lopsided));
    // A value that is not a number is within nothing, wherever it is.
    for which in 0..5 {
        let mut broken = reading(940, 1.0, [1.0, 1.0], [1.0, 1.0], 0.0);
        match which {
            0 => broken.median = f64::NAN,
            1 => broken.halves[0] = f64::NAN,
            2 => broken.halves[1] = f64::NAN,
            3 => broken.a_first = f64::NAN,
            _ => broken.b_first = f64::NAN,
        }
        assert_eq!(gate(&broken).len(), 1, "{which}: {:?}", gate(&broken));
    }
}

#[test]
fn by_blocks_the_halves_and_the_orders_are_held_too() {
    // Blocks spread by 0.002 about their medians: 47 in all, 23 and 24 of the halves, 23 of each order.
    let wobble =
        |about: f64, count: usize| -> Vec<f64> { (0..count).map(|at| about + [0.002, -0.002, 0.0][at % 3]).collect() };
    let blocked = |halves: [f64; 2], orders: [f64; 2]| {
        let mut blocked = reading(940, 1.0, [1.0, 1.0], [1.0, 1.0], 0.5);
        blocked.blocks = [wobble(halves[0], 23), wobble(halves[1], 24)].concat();
        blocked.order_blocks = [wobble(orders[0], 23), wobble(orders[1], 23)];
        blocked
    };
    assert_eq!(gate(&blocked([1.0, 1.0], [1.0, 1.0])), Vec::<String>::new());
    // A half 0.01 off, which the pairs' limit of 2.6% would pass: the median of all is still about one.
    let half = gate(&blocked([1.0, 1.01], [1.0, 1.0]));
    assert!(half.iter().any(|failing| failing.contains("half 2")), "{half:?}");
    let half = gate(&blocked([0.99, 1.0], [1.0, 1.0]));
    assert!(half.iter().any(|failing| failing.contains("half 1")), "{half:?}");
    // The orders 0.005 apart: past three errors of the two medians, and within three of two blocks' spread.
    let orders = gate(&blocked([1.0, 1.0], [0.9975, 1.0025]));
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert!(orders[0].contains("the order b first"), "{orders:?}");
    // Too few blocks of an order to know their spread.
    let mut few = blocked([1.0, 1.0], [1.0, 1.0]);
    few.order_blocks[1].truncate(1);
    assert_eq!(gate(&few).len(), 1, "{:?}", gate(&few));
    assert!(gate(&few)[0].contains("too few blocks"), "{:?}", gate(&few));
    // The spread is of blocks as a sample of what blocks there could be, over one fewer than there are: 22 blocks
    // of each order 0.002 either side, their spread 0.002 * sqrt(22 / 21), three errors of the two medians' difference
    // 0.002321, where over 22 it would be 0.002267.
    let either =
        |about: f64| -> Vec<f64> { (0..22).map(|at| about + if at % 2 == 0 { 0.002 } else { -0.002 }).collect() };
    let mut sampled = blocked([1.0, 1.0], [1.0, 1.0]);
    sampled.order_blocks = [either(1.0), either(1.0023)];
    assert_eq!(gate(&sampled), Vec::<String>::new());
    sampled.order_blocks = [either(1.0), either(1.00235)];
    assert_eq!(gate(&sampled).len(), 1, "{:?}", gate(&sampled));
    // Another build by blocks: its halves far from one and near each other are read, and far from each other not.
    let floor = [reading(940, 1.0, [1.0, 1.0], [1.0, 1.0], 0.0)];
    let mut b = blocked([0.9, 0.9], [0.9, 0.9]);
    b.median = 0.9;
    assert_eq!(taken(&floor, &b).map(|by| by.is_some()), Ok(true));
    let mut cold = blocked([0.9, 0.91], [0.9, 0.9]);
    cold.median = 0.9;
    assert!(taken(&floor, &cold).is_err());
}
