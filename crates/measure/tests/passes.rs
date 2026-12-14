//! The order a row is run in on the two stores: each timed in passes of its own, the other at rest.

use std::time::Duration;

use hardwood_measure::passes::{self, Pair, Store};

/// What was asked of the pair, in the order asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Rest,
    Ran(Store, u64),
}

/// A pair that runs nothing and writes down what it was asked, failing where it is told to.
#[derive(Default)]
struct Written {
    asked: Vec<Asked>,
    fails_at: Option<Asked>,
}

/// How long the pair says an item took on a store: no two the same.
fn took(on: Store, item: u64) -> Duration {
    Duration::from_nanos(item * 2 + u64::from(on == Store::Door) + 1)
}

impl Pair<u64> for Written {
    type Error = Asked;

    fn run(&mut self, on: Store, what: &u64) -> Result<Duration, Asked> {
        let asked = Asked::Ran(on, *what);
        self.asked.push(asked);
        if self.fails_at == Some(asked) { Err(asked) } else { Ok(took(on, *what)) }
    }

    fn rest(&mut self) -> Result<(), Asked> {
        self.asked.push(Asked::Rest);
        if self.fails_at == Some(Asked::Rest) { Err(Asked::Rest) } else { Ok(()) }
    }
}

fn ran(on: Store, items: std::ops::Range<u64>) -> impl Iterator<Item = Asked> {
    items.map(move |item| Asked::Ran(on, item))
}

#[test]
fn a_row_is_four_passes_each_store_alone_and_both_at_rest_before_each() {
    let (first, second): (Vec<u64>, Vec<u64>) = ((0..4).collect(), (4..8).collect());
    let mut pair = Written::default();
    let row = passes::alone(&mut pair, [&first, &second], 1).expect("nothing fails");
    // The first half on LMDB and then on the door, the second on the door and then on LMDB: neither is always the
    // one that follows the other. Both are at rest before each pass, and nothing of one is run inside the other's.
    let expected: Vec<Asked> = [Asked::Rest]
        .into_iter()
        .chain(ran(Store::Lmdb, 0..4))
        .chain([Asked::Rest])
        .chain(ran(Store::Door, 0..4))
        .chain([Asked::Rest])
        .chain(ran(Store::Door, 4..8))
        .chain([Asked::Rest])
        .chain(ran(Store::Lmdb, 4..8))
        .collect();
    assert_eq!(pair.asked, expected);
    // The first of each pass is run and not kept, and what is kept is in the order it was run.
    let kept = |on| [1, 2, 3, 5, 6, 7].map(|item| took(on, item)).to_vec();
    assert_eq!(row.lmdb, kept(Store::Lmdb));
    assert_eq!(row.door, kept(Store::Door));
}

#[test]
fn each_store_is_asked_everything_once_in_the_order_it_was_made() {
    // A plan is made once and run once on each store, in the order made: whatever the halves' lengths.
    for (first, second, settling) in [(0_u64, 0_u64, 0_usize), (1, 0, 0), (0, 3, 2), (5, 2, 0), (3, 3, 3), (2, 6, 9)] {
        let (a, b): (Vec<u64>, Vec<u64>) = ((0..first).collect(), (first..first + second).collect());
        let mut pair = Written::default();
        let row = passes::alone(&mut pair, [&a, &b], settling).expect("nothing fails");
        for on in [Store::Lmdb, Store::Door] {
            let asked: Vec<Asked> =
                pair.asked.iter().copied().filter(|asked| matches!(asked, Asked::Ran(of, _) if *of == on)).collect();
            assert_eq!(asked, ran(on, 0..first + second).collect::<Vec<_>>(), "{first} and {second}");
        }
        assert_eq!(pair.asked.iter().filter(|asked| **asked == Asked::Rest).count(), 4, "{first} and {second}");
        let kept = |on| {
            let of = |half: &[u64]| half.iter().skip(settling).map(|item| took(on, *item)).collect::<Vec<_>>();
            [of(&a), of(&b)].concat()
        };
        assert_eq!(row.lmdb, kept(Store::Lmdb), "{first} and {second} after {settling}");
        assert_eq!(row.door, kept(Store::Door), "{first} and {second} after {settling}");
    }
}

#[test]
fn a_failure_ends_the_row_where_it_fell() {
    let (first, second): (Vec<u64>, Vec<u64>) = ((0..3).collect(), (3..6).collect());
    for fails_at in [
        Asked::Rest,
        Asked::Ran(Store::Lmdb, 1),
        Asked::Ran(Store::Door, 0),
        Asked::Ran(Store::Door, 4),
        Asked::Ran(Store::Lmdb, 5),
    ] {
        let mut pair = Written { asked: Vec::new(), fails_at: Some(fails_at) };
        assert_eq!(passes::alone(&mut pair, [&first, &second], 1).err(), Some(fails_at));
        assert_eq!(pair.asked.last(), Some(&fails_at), "nothing is asked after what failed");
        assert_eq!(pair.asked.iter().filter(|asked| **asked == fails_at).count(), 1);
    }
}
