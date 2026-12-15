//! A branch written again over the separators it was read with is its page with what it says of its children written
//! over, and no entry of it is laid (W38).

use std::ops::Bound;

use hardwood_format::catalog::{Field, Layout};
use hardwood_format::seq::Seq;
use hardwood_kernel::tree::{At, Db};
use hardwood_sim::Sim;

const WHICH: [u8; 16] = *b"a database's own";

fn row(n: u64) -> Vec<u8> {
    format!("row/{n:06}").into_bytes()
}

/// Twenty thousand rows of a hundred bytes: some six hundred leaves under a dozen branches under a root.
fn twenty_thousand() -> Db<Sim> {
    let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    for n in 0..20_000 {
        db.put(b"t", &row(n), &[n as u8; 100]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    db
}

/// Every row is what `value` says it is, read from the file by a store that believes nothing, and the tree is whole.
fn holds(db: &mut Db<Sim>, rows: u64, value: impl Fn(u64) -> Option<Vec<u8>>) {
    db.forget();
    db.verify(Seq::NONE).expect("the tree is whole");
    for n in 0..rows {
        assert_eq!(db.get(At::Newest, b"t", &row(n)).expect("it is read"), value(n), "row {n}");
    }
}

/// The figure written before it was built: a commit that puts over one row in each of fifty leaves, under every
/// branch of the tree, lays no entry of a branch. Each leaf is written as one page under the separator it had, so
/// every branch over them, and the root over those, has the separators it was read with.
#[test]
fn a_commit_that_changes_rows_where_they_lie_lays_no_entry_of_a_branch() {
    let mut db = twenty_thousand();
    let loaded = db.entries_laid();
    assert!(loaded >= 500, "{loaded} entries laid for a tree of twenty thousand rows");
    for fill in [1u8, 2] {
        db.begin().expect("no write is open");
        for n in (0..20_000).step_by(400) {
            db.put(b"t", &row(n), &[fill; 100]).expect("a write is open");
        }
        db.commit().expect("it is committed");
        let laid = db.entries_laid() - loaded;
        assert_eq!(laid, 0, "{laid} entries laid by a commit that put over fifty rows where they lay, fill {fill}");
    }
    holds(&mut db, 20_000, |n| Some(if n % 400 == 0 { vec![2; 100] } else { vec![n as u8; 100] }));
}

/// A branch one of whose leaves is cut in two has an entry more, and is laid entry by entry, as it was: it alone.
/// The root over it has the separators it had, and the branches beside it had only a row put over.
#[test]
fn a_branch_whose_leaf_is_cut_in_two_is_laid_and_those_beside_it_are_written_over() {
    let mut db = twenty_thousand();
    let before = db.entries_laid();
    db.begin().expect("no write is open");
    for n in (0..20_000).step_by(400) {
        db.put(b"t", &row(n), &[9; 100]).expect("a write is open");
    }
    // Forty rows between two that are there: more than the leaf they fall in holds with what it has.
    for n in 0..40u64 {
        let key = format!("row/010000/{n:02}").into_bytes();
        db.put(b"t", &key, &[7; 100]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    let laid = db.entries_laid() - before;
    assert!((2..=130).contains(&laid), "{laid} entries laid: one branch's, whose leaf was cut in two");
    holds(&mut db, 20_000, |n| Some(if n % 400 == 0 { vec![9; 100] } else { vec![n as u8; 100] }));
    for n in 0..40u64 {
        let key = format!("row/010000/{n:02}").into_bytes();
        assert_eq!(db.get(At::Newest, b"t", &key).expect("it is read"), Some(vec![7; 100]));
    }
}

/// A branch one of whose leaves comes to hold nothing has an entry fewer, and is laid: nothing is written over a
/// page that had the entry.
#[test]
fn a_branch_whose_leaf_comes_to_hold_nothing_is_laid() {
    let mut db = twenty_thousand();
    let before = db.entries_laid();
    db.begin().expect("no write is open");
    for n in 10_000..10_200 {
        db.delete(b"t", &row(n)).expect("a write is open");
    }
    db.commit().expect("it is committed");
    let laid = db.entries_laid() - before;
    assert!(laid >= 2, "{laid} entries laid by a commit that emptied leaves");
    holds(&mut db, 20_000, |n| (!(10_000..10_200).contains(&n)).then(|| vec![n as u8; 100]));
}

/// A write that spills what it has in memory, puts more and commits: what it spilled were branches written over
/// their separators with the write's own pages under them, and the commit's are written over those.
#[test]
fn a_write_that_spills_writes_its_branches_over_their_separators_twice() {
    let mut db = twenty_thousand();
    db.set_bound(16);
    let before = db.entries_laid();
    db.begin().expect("no write is open");
    for fill in [3u8, 4] {
        for n in (0..20_000).step_by(100) {
            db.put(b"t", &row(n), &[fill; 100]).expect("a write is open");
        }
    }
    db.commit().expect("it is committed");
    let laid = db.entries_laid() - before;
    assert_eq!(laid, 0, "{laid} entries laid by a write that spilled and put over rows where they lay");
    holds(&mut db, 20_000, |n| Some(if n % 100 == 0 { vec![4; 100] } else { vec![n as u8; 100] }));
}

/// Separators that go on elsewhere: a branch that has one is laid entry by entry, as it was, and is what it was.
#[test]
fn a_branch_with_a_separator_that_goes_on_elsewhere_is_laid() {
    // Keys that are the same for more bytes than a prefix and an entry hold between them: what tells one from the
    // next lies past both, so every separator goes on elsewhere.
    let long = |n: u64| {
        let mut key = vec![b'k'; 1_100];
        key.extend_from_slice(format!("/{n:04}").as_bytes());
        key
    };
    let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    for n in 0..400 {
        db.put(b"t", &long(n), &[n as u8; 300]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    let before = db.entries_laid();
    db.begin().expect("no write is open");
    for n in (0..400).step_by(7) {
        db.put(b"t", &long(n), &[5; 300]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    assert!(db.entries_laid() > before, "a branch whose separators go on elsewhere is laid entry by entry");
    db.forget();
    db.verify(Seq::NONE).expect("the tree is whole");
    for n in 0..400 {
        let value = if n % 7 == 0 { vec![5; 300] } else { vec![n as u8; 300] };
        assert_eq!(db.get(At::Newest, b"t", &long(n)).expect("it is read"), Some(value), "row {n}");
    }
}

/// Whatever row a range cut out of the tree begins at, and whatever row one cut from its start ends at, what is left
/// is whole and is the rows outside the range. Among the rows are those a leaf begins at: there the cut takes whole
/// leaves from a branch and reads none of them, and the branch is left fewer entries than its page, each a page
/// still, and is laid. And among them is the row a branch begins at: there the branch after the cut comes first
/// under the root, each of its entries a page still and all its page's, and it is laid under the root's fence and
/// not written over the separator it had, which a build with checks holds to what a writer lays.
#[test]
fn a_branch_a_range_is_cut_from_or_cut_up_to_is_laid() {
    const ROWS: u64 = 420;
    let value = |n: u64| vec![n as u8; 700];
    let mut laid = 0;
    for at in (0..=ROWS).step_by(1) {
        for (low, high) in [(0, at), (at, ROWS)] {
            // Five rows to a leaf: some eighty leaves under two branches or three, under a root.
            let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
            db.begin().expect("no write is open");
            for n in 0..ROWS {
                db.put(b"t", &row(n), &value(n)).expect("a write is open");
            }
            db.commit().expect("it is committed");
            let before = db.entries_laid();
            db.begin().expect("no write is open");
            let range = (Bound::Included(row(low)), Bound::Excluded(row(high)));
            assert_eq!(db.delete_range(b"t", &range), Ok(high - low), "{low} to {high}");
            db.commit().expect("it is committed");
            laid += db.entries_laid() - before;
            holds(&mut db, ROWS, |n| (!(low..high).contains(&n)).then(|| value(n)));
        }
    }
    assert!(laid > 0, "no cut left a branch to be laid");
}

/// A branch written over its separators says of each child what the child sums to now, and its parent the same of
/// it: over the whole tree and over ranges that take whole branches and whole leaves, the sum and the least and
/// greatest of a tree whose rows were put over where they lay are those of a tree made with the same rows at once.
#[test]
fn a_branch_written_over_says_what_its_children_sum_to() {
    use hardwood_kernel::tree::{Field, Layout};
    let layout = Layout { sum: Some(Field { at: 0, width: 8 }), least_and_greatest: Some(Field { at: 8, width: 8 }) };
    let value = |n: u64, fill: u64| {
        let (summed, ordered) = (n * 3 + fill, n ^ (fill << 20));
        [&summed.to_be_bytes()[..], &ordered.to_be_bytes()[..], &[n as u8; 84][..]].concat()
    };
    let made = |fill: &dyn Fn(u64) -> u64| {
        let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
        db.begin().expect("no write is open");
        db.create_tree(b"t", layout).expect("it is not there");
        for n in 0..20_000 {
            db.put(b"t", &row(n), &value(n, fill(n))).expect("a write is open");
        }
        db.commit().expect("it is committed");
        db
    };
    let mut over = made(&|_| 0);
    let before = over.entries_laid();
    over.begin().expect("no write is open");
    for n in (0..20_000).step_by(400) {
        over.put(b"t", &row(n), &value(n, 9)).expect("a write is open");
    }
    over.commit().expect("it is committed");
    assert_eq!(over.entries_laid(), before, "the branches over the rows put were written over");
    let mut at_once = made(&|n| if n % 400 == 0 { 9 } else { 0 });
    let from_to = |from: u64, to: u64| (Bound::Included(row(from)), Bound::Excluded(row(to)));
    let ranges = [
        (Bound::Unbounded, Bound::Unbounded),
        from_to(1_000, 19_000),
        from_to(0, 10_000),
        from_to(9_000, 20_000),
        from_to(400, 401),
        from_to(401, 800),
    ];
    for range in &ranges {
        let (summed, ordered) =
            (at_once.sum(At::Newest, b"t", range), at_once.least_and_greatest(At::Newest, b"t", range));
        assert!(summed.is_ok() && matches!(ordered, Ok(Some(_))), "{range:?}: {summed:?}, {ordered:?}");
        assert_eq!(over.sum(At::Newest, b"t", range), summed, "the sum over {range:?}");
        assert_eq!(over.least_and_greatest(At::Newest, b"t", range), ordered, "the least and greatest over {range:?}");
    }
    over.forget();
    over.verify(Seq::NONE).expect("the tree is whole");
}

/// The figure written before it was built (W38b): to find what it stops using, a commit asks after the pages its
/// write read, and after no child a branch still has as the page its own page names. Fifty rows are put over, one
/// in each of fifty leaves, under every branch of a tree of some six hundred leaves: the root is asked after, the
/// dozen branches under it, the fifty leaves, and the catalog's page, where every leaf of the tree was.
#[test]
fn a_commit_asks_after_the_pages_its_write_read_and_no_child_a_branch_kept() {
    let mut db = twenty_thousand();
    for fill in [1u8, 2] {
        let before = db.asked_after();
        db.begin().expect("no write is open");
        for n in (0..20_000).step_by(400) {
            db.put(b"t", &row(n), &[fill; 100]).expect("a write is open");
        }
        db.commit().expect("it is committed");
        let asked = db.asked_after() - before;
        assert!((52..=72).contains(&asked), "{asked} pages asked after by a commit of fifty leaves, fill {fill}");
    }
    holds(&mut db, 20_000, |n| Some(if n % 400 == 0 { vec![2; 100] } else { vec![n as u8; 100] }));
}

/// The figure written before it was built (W39): a write that passes through a branch has of it the page it read
/// and the children it read under it, and its commit goes over those children and no other entry of the branch.
/// Fifty rows are put over, one in each of fifty leaves, under every branch of a tree of some six hundred leaves: the
/// dozen entries of the root that were read and the fifty of the branches under it, once for each time the commit
/// goes over the write's tree, where every entry of every branch was made in memory and gone over each time.
#[test]
fn a_write_and_its_commit_go_over_the_entries_the_write_read_and_no_other() {
    let mut db = twenty_thousand();
    for fill in [1u8, 2] {
        let before = db.entries_gone_over();
        db.begin().expect("no write is open");
        for n in (0..20_000).step_by(400) {
            db.put(b"t", &row(n), &[fill; 100]).expect("a write is open");
        }
        db.commit().expect("it is committed");
        let over = db.entries_gone_over() - before;
        // Each of the fifty read is gone over once at the least.
        assert!(
            (50..=400).contains(&over),
            "{over} entries of branches gone over by a write of fifty leaves, fill {fill}"
        );
    }
    holds(&mut db, 20_000, |n| Some(if n % 400 == 0 { vec![2; 100] } else { vec![n as u8; 100] }));
}

/// The first entry of a branch keeps its separator when those before it are taken out whole, and covers every key below
/// it all the same: a key put there is counted, summed, walked and taken out, as it is got (the reviewer, on #471).
#[test]
fn a_key_put_before_what_is_left_of_a_branch_that_lost_its_first_entries_is_found_by_every_read() {
    let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    let layout = Layout { sum: Some(Field { at: 0, width: 1 }), least_and_greatest: None };
    db.create_tree(b"t", layout).expect("it is made");
    (0..20_000).for_each(|n| _ = db.put(b"t", &row(n), &[1; 100]).expect("a write is open"));
    db.commit().expect("it is committed");
    db.begin().expect("no write is open");
    assert_eq!(db.delete_range(b"t", &(Bound::Unbounded, Bound::Excluded(row(10_000)))), Ok(10_000));
    db.put(b"t", &row(5), &[7; 100]).expect("a write is open");
    let asked = |db: &mut Db<Sim>, at: At| {
        for below in [Bound::Excluded(row(10)), Bound::Included(row(5)), Bound::Excluded(row(10_000))] {
            let range = (Bound::Unbounded, below);
            let one = vec![(row(5), vec![7; 100])];
            assert_eq!(db.count(at, b"t", &range), Ok(1), "{range:?}");
            assert_eq!(db.sum(at, b"t", &range), Ok(7), "{range:?}");
            assert_eq!(db.scan(at, b"t", &range, false, usize::MAX), Ok(one.clone()), "{range:?}");
            assert_eq!(db.scan(at, b"t", &range, true, usize::MAX), Ok(one), "{range:?}");
        }
        // And a range that begins after it and before that separator is not of it.
        let after = (Bound::Included(row(6)), Bound::Unbounded);
        assert_eq!((db.count(at, b"t", &after), db.sum(at, b"t", &after)), (Ok(10_000), Ok(10_000)));
        let after = (Bound::Excluded(row(5)), Bound::Unbounded);
        assert_eq!((db.count(at, b"t", &after), db.sum(at, b"t", &after)), (Ok(10_000), Ok(10_000)));
        assert_eq!(db.get(at, b"t", &row(5)), Ok(Some(vec![7; 100])));
        assert_eq!((db.rank(at, b"t", &row(5)), db.rank(at, b"t", &row(10_000))), (Ok(0), Ok(1)));
        assert_eq!(db.select(at, b"t", 0), Ok(Some((row(5), vec![7; 100]))));
    };
    asked(&mut db, At::Writing);
    let mark = db.savepoint().expect("a write is open");
    assert_eq!(db.delete_range(b"t", &(Bound::Unbounded, Bound::Excluded(row(10)))), Ok(1));
    assert_eq!(db.get(At::Writing, b"t", &row(5)), Ok(None));
    db.rollback(mark).expect("it is rolled back");
    db.commit().expect("it is committed");
    let since = db.seq(At::Newest).expect("it is read");
    asked(&mut db, At::Newest);
    // A commit that writes the row over has changed every range it is in, and the ranges past its leaf it has not.
    db.begin().expect("no write is open");
    db.put(b"t", &row(5), &[8; 100]).expect("a write is open");
    db.commit().expect("it is committed");
    for range in [
        (Bound::Included(row(5)), Bound::Included(row(5))),
        (Bound::Included(row(5)), Bound::Excluded(row(6))),
        (Bound::Unbounded, Bound::Included(row(5))),
        (Bound::Unbounded, Bound::Excluded(row(6))),
    ] {
        assert_eq!(db.changed_since(At::Newest, b"t", &range, since), Ok(true), "{range:?}");
    }
    let far = (Bound::Included(row(15_000)), Bound::Excluded(row(15_010)));
    assert_eq!(db.changed_since(At::Newest, b"t", &far, since), Ok(false));
}

/// Where a write has cut the first branch of the tree away, the branch after it comes to have every key below its own
/// first separator too, and a row put there lies under its first entry, before what its page says that entry begins
/// at. So that separator is no bound of what is under the entry: a range that ends at it has the row, and one that
/// begins at it has not. Each end is taken at every prefix of the first key of the branch, since a separator is a
/// part of that key.
#[test]
fn a_row_put_below_the_first_separator_of_a_branch_is_in_the_ranges_it_is_in() {
    let mut db = twenty_thousand();
    db.begin().expect("no write is open");
    // Up to each of some rows, so that for one of them what is left begins where a branch does.
    for end in (500..3_000).step_by(29) {
        let mark = db.savepoint().expect("a write is open");
        db.delete_range(b"t", &(Bound::Unbounded, Bound::Excluded(row(end)))).expect("a write is open");
        for low in [&b"a"[..], b"b"] {
            db.put(b"t", low, b"low").expect("a write is open");
        }
        let mut model: std::collections::BTreeSet<Vec<u8>> = (end..20_000).map(row).collect();
        model.extend([b"a".to_vec(), b"b".to_vec()]);
        for first in end..end + 60 {
            let key = row(first);
            for len in [3, 4, key.len() - 2, key.len() - 1, key.len()] {
                let at = key[..len].to_vec();
                for range in [
                    (Bound::Unbounded, Bound::Excluded(at.clone())),
                    (Bound::Unbounded, Bound::Included(at.clone())),
                    (Bound::Excluded(b"a".to_vec()), Bound::Excluded(at.clone())),
                ] {
                    let rows: Vec<Vec<u8>> = model.range(range.clone()).cloned().collect();
                    assert_eq!(db.count(At::Writing, b"t", &range), Ok(rows.len() as u64), "{end}: {range:?}");
                    let mut walked = Vec::new();
                    db.scan_with(At::Writing, b"t", &range, false, &mut |key, _| {
                        walked.push(key.to_vec());
                        true
                    })
                    .expect("it is read");
                    assert_eq!(walked, rows, "{end}: {range:?}");
                }
                let from = (Bound::Included(at.clone()), Bound::Unbounded);
                let rows = model.range(from.clone()).count() as u64;
                assert_eq!(db.count(At::Writing, b"t", &from), Ok(rows), "{end}: from {from:?}");
            }
        }
        db.rollback(mark).expect("the mark is there");
    }
}
