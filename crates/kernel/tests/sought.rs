//! A key searched for is ordered against the prefix of each page it is searched in once, and against each key looked
//! at there by what its cell holds past the prefix (W40).

use std::ops::Bound;

use hardwood_kernel::tree::{At, Db};
use hardwood_sim::Sim;

const WHICH: [u8; 16] = *b"a database's own";

/// Every row's key begins alike, as the keys of one table do, so every page has a prefix.
fn row(n: u64) -> Vec<u8> {
    format!("what every key of the tree begins with/{n:06}").into_bytes()
}

/// Twenty thousand rows of a hundred bytes: leaves under branches under a root.
fn twenty_thousand() -> Db<Sim> {
    let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    for n in 0..20_000 {
        db.put(b"t", &row(n), &[n as u8; 100]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    db
}

/// The figure written before it was built: a get orders its key against one prefix for each page it goes into, of a
/// key that is there and of one that is not, where it ordered it against the prefix again at every key it looked at.
#[test]
fn a_get_orders_its_key_against_the_prefix_of_each_page_once() {
    let mut db = twenty_thousand();
    db.forget();
    let (pages, prefixes) = (db.pages_searched(), db.prefixes_ordered());
    for n in (0..20_000).step_by(97) {
        assert_eq!(db.get(At::Newest, b"t", &row(n)), Ok(Some(vec![n as u8; 100])), "row {n}");
        let between = [row(n), b"+".to_vec()].concat();
        assert_eq!(db.get(At::Newest, b"t", &between), Ok(None), "after row {n}");
    }
    let (pages, prefixes) = (db.pages_searched() - pages, db.prefixes_ordered() - prefixes);
    assert_eq!(pages, 2 * 207 * 3 + 1, "a tree of three levels, and the catalog's leaf the once it is searched");
    assert_eq!(prefixes, pages, "{prefixes} prefixes ordered in {pages} pages");
}

/// And inside a write, through a root and a branch held as their pages to a leaf held as its bytes: a put over a
/// row, a get and a delete each order their key against three prefixes, one a level.
#[test]
fn a_change_inside_a_write_orders_its_key_against_one_prefix_a_level() {
    let mut db = twenty_thousand();
    db.begin().expect("no write is open");
    let before = db.prefixes_ordered();
    for n in (0..20_000).step_by(400) {
        assert_eq!(db.put(b"t", &row(n), &[1; 100]), Ok(true));
    }
    let puts = db.prefixes_ordered() - before;
    // And one for the tree's name, in the catalog's leaf, the once the write looks for it: written before as 150.
    assert_eq!(puts, 50 * 3 + 1, "{puts} prefixes ordered by fifty puts");
    for n in (0..20_000).step_by(400) {
        assert_eq!(db.get(At::Writing, b"t", &row(n)), Ok(Some(vec![1; 100])));
    }
    let gets = db.prefixes_ordered() - before - puts;
    assert_eq!(gets, 50 * 3, "{gets} prefixes ordered by fifty gets of what was put");
    for n in (0..20_000).step_by(400) {
        assert_eq!(db.delete(b"t", &row(n)), Ok(true));
    }
    let deletes = db.prefixes_ordered() - before - puts - gets;
    assert_eq!(deletes, 50 * 3, "{deletes} prefixes ordered by fifty deletes");
    db.commit().expect("it is committed");
    assert_eq!(db.count(At::Newest, b"t", &(Bound::Unbounded, Bound::Unbounded)), Ok(20_000 - 50));
}

/// A scan of ten rows orders each of its ends against the prefix of each page it goes into, and against no more: at
/// most four a page of the three it goes down through and the leaf beside the one it began in.
#[test]
fn a_scan_orders_its_ends_against_the_prefix_of_each_page_once() {
    let mut db = twenty_thousand();
    db.forget();
    let before = db.prefixes_ordered();
    let mut scans = 0;
    for n in (0..19_000).step_by(970) {
        let range = (Bound::Included(row(n)), Bound::Excluded(row(n + 10)));
        let rows = db.scan(At::Newest, b"t", &range, false, usize::MAX).expect("it is scanned");
        assert_eq!(rows.len(), 10, "from row {n}");
        scans += 1;
    }
    let prefixes = db.prefixes_ordered() - before;
    assert!(prefixes <= scans * 16, "{prefixes} prefixes ordered by {scans} scans of ten rows");
}

/// Inside a write, a scan of a leaf the write has changed orders each of its ends against the leaf's prefix once, as
/// it does of a page (W45), and against the prefix of each of the two branches it goes down through: six a scan of a
/// row the write put.
#[test]
fn a_scan_inside_a_write_orders_its_ends_against_the_prefix_of_the_leaf_it_changed_once() {
    let mut db = twenty_thousand();
    db.begin().expect("no write is open");
    for n in (0..19_000).step_by(970) {
        assert_eq!(db.put(b"t", &row(n), &[1; 100]), Ok(true));
    }
    let before = db.prefixes_ordered();
    let mut scans = 0;
    for n in (0..19_000).step_by(970) {
        let range = (Bound::Included(row(n)), Bound::Included(row(n)));
        let rows = db.scan(At::Writing, b"t", &range, false, usize::MAX).expect("it is scanned");
        assert_eq!(rows, [(row(n), vec![1; 100])], "row {n}");
        scans += 1;
    }
    let prefixes = db.prefixes_ordered() - before;
    assert_eq!(prefixes, scans * 6, "{prefixes} prefixes ordered by {scans} scans of a row inside a write");
    db.commit().expect("it is committed");
}

/// Inside a write, a key is found under a branch held as its page by the first eight bytes of each separator past
/// what the separators share, as a number kept beside the page once a search has looked at the separator: a
/// separator is read where it lies in the page by the first search that comes to it, and after that only by a
/// search whose key has those eight bytes too. Here none has: a row's key is told from every separator by the six
/// digits it ends with. So fifty puts and a hundred gets read fewer separators than they look at, and the same
/// fifty and hundred again read none.
#[test]
fn a_separator_of_a_branch_held_as_its_page_is_read_from_the_page_by_the_first_search_that_comes_to_it() {
    let mut db = twenty_thousand();
    db.begin().expect("no write is open");
    let mut read = [0; 2];
    for read in &mut read {
        let before = db.separators_ordered();
        for n in (0..20_000).step_by(400) {
            assert_eq!(db.put(b"t", &row(n), &[1; 100]), Ok(true));
            assert_eq!(db.get(At::Writing, b"t", &row(n)), Ok(Some(vec![1; 100])));
            let between = [row(n), b"+".to_vec()].concat();
            assert_eq!(db.get(At::Writing, b"t", &between), Ok(None), "after row {n}");
        }
        *read = db.separators_ordered() - before;
    }
    let [first, again] = read;
    assert!((1..=700).contains(&first), "{first} separators read from their pages by fifty puts and a hundred gets");
    assert_eq!(again, 0, "{again} separators read from their pages by the same fifty and hundred again");
    db.commit().expect("it is committed");
}

/// A row whose key is told from the others of its group only past the first eight bytes the groups do not share:
/// its group, of which there are five, twelve bytes every key has, and then its number.
fn grouped(n: u64) -> Vec<u8> {
    format!("g/{}/{:012}/{n:06}", n / 4_000, 0).into_bytes()
}

/// Where separators begin alike for more than eight bytes past what they all share, as under a branch whose keys are
/// of more than one group, the first eight bytes tell a key's group and no more, and the key is ordered against the
/// separators of that group where they lie, by halving among them. Under a branch whose keys are of one group the
/// separators share the group too, and none is read. Written before it: no more than four a get, where nine; and
/// every answer is as the rows say.
#[test]
fn a_key_among_separators_that_begin_alike_is_ordered_against_those_alone() {
    let mut db = Db::create(Sim::new(), 4096, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    for n in 0..20_000 {
        db.put(b"t", &grouped(n), &[n as u8; 100]).expect("a write is open");
    }
    db.commit().expect("it is committed");
    db.begin().expect("no write is open");
    // A put over each row got, so that the write holds the branches over it as their pages.
    for n in (0..20_000).step_by(97) {
        assert_eq!(db.put(b"t", &grouped(n), &[n as u8; 100]), Ok(true));
    }
    let before = db.separators_ordered();
    let mut gets = 0;
    for n in (0..20_000).step_by(97) {
        assert_eq!(db.get(At::Writing, b"t", &grouped(n)), Ok(Some(vec![n as u8; 100])), "row {n}");
        let between = [grouped(n), b"+".to_vec()].concat();
        assert_eq!(db.get(At::Writing, b"t", &between), Ok(None), "after row {n}");
        gets += 2;
    }
    let read = db.separators_ordered() - before;
    assert!(read > 0 && read <= gets * 4, "{read} separators read from their pages by {gets} gets");
    db.commit().expect("it is committed");
}
