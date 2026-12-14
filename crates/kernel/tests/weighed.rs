//! How often a write is weighed against its bound (`docs/track.md`, W36). To weigh a write is to walk everything it
//! has in memory, so a write is weighed only when what it has could be past the bound: no more than it had when it
//! was last weighed and what has been brought in since.

use hardwood_kernel::tree::{At, Db};
use hardwood_sim::Sim;

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;
/// The bound the cases set, in pages: a write is let bring an eighth of it between two looks at what it has.
const BOUND: usize = 64;
const ROWS: usize = 20_000;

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
                db.put(b"t", &key(n), &[n as u8; 100]).expect("a write is open");
            }
        });
    }
    db.set_bound(BOUND);
    db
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
