//! How often a write is weighed against its bound (`docs/track.md`, W36). To weigh a write is to walk everything it
//! has in memory, so a write is weighed only when what it has could be past the bound: no more than it had when it
//! was last weighed and what has been brought in since.

use std::ops::Bound;

use hardwood_format::PageNumber;
use hardwood_format::leaf::Spill;
use hardwood_kernel::tree::{At, Db};
use hardwood_sim::Sim;

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;
/// The bound the cases set, in pages: a write is let bring an eighth of it between two looks at what it has.
const BOUND: usize = 64;
const ROWS: usize = 20_000;

const ALL: (Bound<Vec<u8>>, Bound<Vec<u8>>) = (Bound::Unbounded, Bound::Unbounded);

fn key(n: usize) -> Vec<u8> {
    format!("row/{n:06}").into_bytes()
}

fn commit(db: &mut Db<Sim>, write: impl FnOnce(&mut Db<Sim>)) {
    db.begin().expect("no write is open");
    write(db);
    db.commit().expect("it is committed");
}

/// A tree of [`ROWS`] rows of a hundred bytes, some thirty to a leaf, and the bound set to [`BOUND`] pages.
fn grown() -> Db<Sim> {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    for from in (0..ROWS).step_by(5_000) {
        commit(&mut db, |db| {
            for n in from..from + 5_000 {
                put(db, b"t", &key(n), &[n as u8; 100]);
            }
        });
    }
    db.set_bound(BOUND);
    db
}

fn put(db: &mut Db<Sim>, tree: &[u8], key: &[u8], value: &[u8]) {
    db.put(tree, key, value).expect("a write is open");
}

/// Change the `n`th of rows a hundred apart, which is a row of a leaf no other of them is in: the leaf is brought
/// into the write, a page of it.
fn change(db: &mut Db<Sim>, n: usize, with: u8) {
    assert_eq!(db.put(b"t", &key(n * 100), &[with; 100]), Ok(true), "row {n} is there");
}

fn changed(db: &mut Db<Sim>, n: usize) -> Option<Vec<u8>> {
    db.get(At::Newest, b"t", &key(n * 100)).expect("it is read")
}

/// A write that begins has nothing in memory, whatever the write before it had and brought: twenty writes of six
/// leaves each, after one that was weighed with nearly the bound in memory and did not spill, are not weighed at
/// all. Each brings more than an eighth of the bound, so each is looked at, and has some ten pages.
#[test]
fn a_write_is_not_weighed_for_what_the_write_before_it_had_or_brought() {
    let mut db = grown();
    db.begin().expect("no write is open");
    let mut leaves = 0;
    while db.weighings() == 0 {
        change(&mut db, leaves, 1);
        leaves += 1;
    }
    assert!(db.spilled_pages().is_empty(), "{leaves} leaves are under the bound");
    assert!(db.held_pages() > BOUND - BOUND / 8, "and nearly at it");
    db.commit().expect("it is committed");
    for round in 0..20 {
        commit(&mut db, |db| (0..6).for_each(|leaf| change(db, leaves + round * 6 + leaf, 2)));
    }
    assert_eq!(db.weighings(), 1, "writes of ten pages under a bound of {BOUND}");
    for n in 0..200 {
        let with = if n < leaves {
            1
        } else if n < leaves + 120 {
            2
        } else {
            (n * 100) as u8
        };
        assert_eq!(changed(&mut db, n), Some(vec![with; 100]), "row {n}");
    }
}

/// A write is first weighed when what it has brought could be more than the bound, and not at each eighth of the
/// bound on the way there; and once it has spilled it has nothing, and is not weighed until it could be past the
/// bound again. Two hundred leaves are three times the bound and more: it is weighed a few times, where at every
/// eighth it was twenty-five.
#[test]
fn a_write_is_weighed_when_what_it_has_could_be_past_its_bound() {
    let mut db = grown();
    db.begin().expect("no write is open");
    let (mut first, mut most) = (None, 0);
    for n in 0..100 {
        let held = db.held_pages();
        change(&mut db, n, 3);
        if first.is_none() && db.weighings() > 0 {
            first = Some(held);
        }
        most = most.max(db.held_pages());
    }
    let first = first.expect("a write of a hundred leaves is weighed");
    assert!(first >= BOUND - BOUND / 8, "first weighed with {first} pages in memory, under a bound of {BOUND}");
    assert!(!db.spilled_pages().is_empty(), "it spilled");
    assert!(most <= BOUND + BOUND / 8 + 2, "it had {most} pages in memory at the most, under a bound of {BOUND}");
    (100..200).for_each(|n| change(&mut db, n, 3));
    assert!(db.weighings() <= 6, "weighed {} times", db.weighings());
    db.commit().expect("it is committed");
    for n in 0..200 {
        assert_eq!(changed(&mut db, n), Some(vec![3; 100]), "row {n}");
    }
}

/// A write gone back to a mark has what it had at the mark, which is not what it was last weighed with: it spilled
/// after the mark, and was weighed as having nothing. It is weighed anew at its next look, and a build with checks
/// stops a write that is let go on unweighed with more than it was weighed at and has brought since.
#[test]
fn a_write_gone_back_to_a_mark_is_weighed_anew() {
    let mut db = grown();
    db.begin().expect("no write is open");
    (0..40).for_each(|n| change(&mut db, n, 4));
    let at_the_mark = db.held_pages();
    assert_eq!(db.weighings(), 0, "forty leaves are under the bound");
    let mark = db.savepoint().expect("a write is open");
    (40..90).for_each(|n| change(&mut db, n, 5));
    assert!(!db.spilled_pages().is_empty(), "it spilled after the mark");
    let before = db.weighings();
    db.rollback(mark).expect("the mark is there");
    assert_eq!(db.held_pages(), at_the_mark, "it has what it had at the mark");
    (90..100).for_each(|n| change(&mut db, n, 6));
    assert!(db.weighings() > before, "it is weighed once it is gone back");
    db.commit().expect("it is committed");
    for n in 0..100 {
        let with = if n < 40 {
            4
        } else if n < 90 {
            (n * 100) as u8
        } else {
            6
        };
        assert_eq!(changed(&mut db, n), Some(vec![with; 100]), "row {n}");
    }
}

/// A key of 496 bytes, all but its last six shared with every other: a leaf of such keys has what they share once,
/// and as rows has it once a row, some four times the page.
fn long_key(n: usize) -> Vec<u8> {
    let mut key = vec![b'k'; 490];
    key.extend(format!("{n:06}").into_bytes());
    key
}

/// What a write has in memory at the most over `steps`, looked at after each.
fn most(db: &mut Db<Sim>, steps: impl IntoIterator<Item = usize>, mut step: impl FnMut(&mut Db<Sim>, usize)) -> usize {
    let mut most = 0;
    for n in steps {
        step(db, n);
        most = most.max(db.held_pages());
    }
    most
}

/// Each place a write comes to have more in memory counts it as brought, or the write is let past its bound unseen.
/// The five cases from here are those places, one each. A build with checks stops at the first look that is left
/// out with more in memory than was counted, and any build has the write past its bound.
///
/// A tree made in a write is a leaf laid for it, a page: two hundred trees of a row each are held to the bound.
#[test]
fn a_leaf_made_for_a_tree_that_has_none_is_brought() {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    db.set_bound(BOUND);
    db.begin().expect("no write is open");
    let most = most(&mut db, 0..200, |db, n| {
        assert_eq!(db.put(format!("tree/{n:03}").as_bytes(), b"k", b"v"), Ok(false));
    });
    assert!(!db.spilled_pages().is_empty(), "it spilled");
    assert!(most <= BOUND + BOUND / 8 + 2, "it had {most} pages in memory at the most, under a bound of {BOUND}");
    db.commit().expect("it is committed");
    assert_eq!(db.get(At::Newest, b"tree/199", b"k"), Ok(Some(b"v".to_vec())));
}

/// A tree of more than a leaf with everything cut out of it by a range is a branch of nothing, and a put into it
/// makes a way down, a page for each level: a hundred such trees are held to the bound. The range is from the key
/// of no bytes on, which is every key: a range with no bounds at all takes the tree's root away and reads nothing.
#[test]
fn a_way_down_made_under_a_branch_cut_empty_is_brought() {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    let tree = |n: usize| format!("tree/{n:03}").into_bytes();
    for from in (0..100).step_by(10) {
        commit(&mut db, |db| {
            for n in from..from + 10 {
                (0..80).for_each(|row| put(db, &tree(n), &key(row), &[row as u8; 100]));
            }
        });
    }
    db.set_bound(BOUND);
    db.begin().expect("no write is open");
    let most = most(&mut db, 0..100, |db, n| {
        assert_eq!(db.delete_range(&tree(n), &(Bound::Included(Vec::new()), Bound::Unbounded)), Ok(80));
        assert_eq!(db.put(&tree(n), b"k", b"v"), Ok(false));
    });
    assert!(!db.spilled_pages().is_empty(), "it spilled");
    assert!(most <= BOUND + BOUND / 8 + 3, "it had {most} pages in memory at the most, under a bound of {BOUND}");
    db.commit().expect("it is committed");
    assert_eq!(db.count(At::Newest, &tree(99), &ALL), Ok(1));
}

/// A value a cell could hold, linked as one that lies elsewhere, is a row no leaf holds, and its leaf is held as
/// rows from then on (its commit is refused): rows are whole keys, here some four pages of them where the leaf was
/// one, and the write is weighed as having them.
#[test]
fn a_leaf_turned_into_rows_by_a_change_is_brought_as_its_rows() {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    commit(&mut db, |db| {
        (0..25).for_each(|n| put(db, b"t", &long_key(n), &[n as u8; 100]));
    });
    db.set_bound(8);
    db.begin().expect("no write is open");
    let short = Spill { len: 100, page: PageNumber::new(9).expect("not page 0"), hash: [7; 16], head: false };
    assert_eq!(db.link(b"t", &long_key(3), short), Ok(true));
    assert_eq!(db.held_pages(), 4, "twenty-five rows of 596 bytes and more");
    // Its next look is at the next thing it does.
    assert_eq!(db.put(b"u", b"k", b"v"), Ok(false));
    assert_eq!(db.weighings(), 0, "five pages, under a bound of 8");
}

/// A value in pages of its own, appended to in a leaf held as rows, has its last page in memory where it had
/// nothing: forty of them appended to are held to the bound.
#[test]
fn a_value_come_to_be_more_in_memory_in_a_leaf_held_as_rows_is_brought() {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    db.write_by_rows(true);
    commit(&mut db, |db| {
        (0..40).for_each(|n| put(db, b"t", &key(n), &vec![n as u8; 6_000]));
    });
    db.set_bound(8);
    db.begin().expect("no write is open");
    let most = most(&mut db, 0..40, |db, n| assert_eq!(db.append(b"t", &key(n), b"x"), Ok(true)));
    assert!(!db.spilled_pages().is_empty(), "it spilled");
    assert!(most <= 8 + 1 + 2, "it had {most} pages in memory at the most, under a bound of 8");
    db.commit().expect("it is committed");
    let mut whole = vec![39; 6_000];
    whole.push(b'x');
    assert_eq!(db.get(At::Newest, b"t", &key(39)), Ok(Some(whole)));
}

/// A leaf a write holds as its page's bytes is turned into rows where a range is cut from it: whole keys, some four
/// pages where the leaf was one. Thirty leaves put into and then cut from are held to the bound.
#[test]
fn a_leaf_turned_into_rows_by_a_cut_is_brought_as_its_rows() {
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    commit(&mut db, |db| {
        (0..1_000).for_each(|n| put(db, b"t", &long_key(n), &[n as u8; 100]));
    });
    db.set_bound(BOUND);
    db.begin().expect("no write is open");
    // Rows thirty apart are a leaf apart or nearly: one changed, and the row after it cut out.
    let most = most(&mut db, 0..30, |db, n| {
        assert_eq!(db.put(b"t", &long_key(n * 30), &[0; 100]), Ok(true));
        let one = (Bound::Included(long_key(n * 30 + 1)), Bound::Included(long_key(n * 30 + 1)));
        assert_eq!(db.delete_range(b"t", &one), Ok(1));
    });
    assert!(!db.spilled_pages().is_empty(), "it spilled");
    assert!(most <= BOUND + BOUND / 8 + 5, "it had {most} pages in memory at the most, under a bound of {BOUND}");
    db.commit().expect("it is committed");
    assert_eq!(db.count(At::Newest, b"t", &ALL), Ok(970));
}

/// A tree a write cut everything out of is given a way down made for the next row put in it, and what is made is
/// counted as brought, as what is read is: rows put one each into many such trees hold the write to its bound, where
/// each counted at its own few bytes would have it hold a page for each tree and never be weighed.
#[test]
fn a_way_down_made_under_a_tree_cut_to_nothing_is_counted_as_brought() {
    const TREES: usize = 300;
    let mut db = Db::create(Sim::new(), PAGE, WHICH).expect("an empty file takes a database");
    let name = |tree: usize| format!("tree/{tree:04}").into_bytes();
    commit(&mut db, |db| {
        for tree in 0..TREES {
            (0..100).for_each(|n| put(db, &name(tree), &key(n), &[7; 100]));
        }
    });
    db.set_bound(BOUND);
    db.begin().expect("no write is open");
    for tree in 0..TREES {
        assert_eq!(db.delete_range(&name(tree), &ALL), Ok(100), "tree {tree}");
    }
    let mut most = 0;
    for tree in 0..TREES {
        put(&mut db, &name(tree), b"one", b"row");
        most = most.max(db.held_pages());
    }
    assert!(most <= BOUND + BOUND / 8 + 2, "it had {most} pages in memory at the most, under a bound of {BOUND}");
    db.commit().expect("it is committed");
    for tree in 0..TREES {
        assert_eq!(db.get(At::Newest, &name(tree), b"one"), Ok(Some(b"row".to_vec())), "tree {tree}");
    }
}
