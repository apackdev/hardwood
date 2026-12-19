//! A caller that finds its metadata absent may initialize only if no user tree is there. Check again
//! under the writer, since another opener can commit between the snapshot and the first write.

use hardwood::{Db, Error, ReadOnly};
use hardwood_exemplars::Place;

fn initialize(db: &Db) -> Result<bool, Error> {
    db.write(|tx| {
        if tx.started_with_user_trees()? {
            return Ok::<_, Error>(false);
        }
        tx.put(b"meta", b"version", b"1")?;
        assert!(!tx.started_with_user_trees()?, "the write's own trees do not count");
        Ok(true)
    })
    .map(|(created, _)| created)
}

fn check(place: &Place, db: &Db, expected: bool) {
    let (found, seq) = db
        .read(|snap| {
            let found = snap.has_user_trees()?;
            assert_eq!(snap.pages_read(), 0, "the snapshot already has the root");
            Ok::<_, Error>(found)
        })
        .expect("read");
    assert_eq!(found, expected);
    // While the writer is open the last changes may still be in the journal alone.
    let read_only = ReadOnly::open(place.path()).expect("it opens to read");
    assert_eq!(read_only.read(|snap| snap.has_user_trees()), Ok((expected, seq)));
    assert_eq!(db.write(|tx| tx.started_with_user_trees()).map(|(found, _)| found), Ok(expected));
}

// holds: use.initialize
#[test]
fn a_fresh_database_and_one_reopened_empty_can_be_initialized() {
    for reopen in [false, true] {
        let place = Place::new(if reopen { "reopened-empty" } else { "fresh" });
        if reopen {
            drop(Db::open(place.path()).expect("it is made"));
        }
        let db = Db::open(place.path()).expect("it opens");
        check(&place, &db, false);
        // The first write after reopening may have recorded the previous epoch.
        check(&place, &db, false);
        assert_eq!(initialize(&db), Ok(true));
        check(&place, &db, true);
        assert_eq!(initialize(&db), Ok(false));
        db.write(|tx| {
            assert!(tx.drop_tree(b"meta")?);
            assert!(tx.started_with_user_trees()?, "the last drop has not committed");
            Ok::<_, Error>(())
        })
        .expect("the last tree is dropped");
        check(&place, &db, false);
    }
}

// holds: use.initialize
#[test]
fn a_foreign_tree_made_since_the_snapshot_prevents_initialization_even_when_empty() {
    let place = Place::new("foreign-tree");
    let db = Db::open(place.path()).expect("it opens");
    assert!(!db.read(|snap| snap.has_user_trees()).expect("read").0);
    db.write(|tx| tx.put(b"foreign", b"k", b"v")).expect("another writer commits");
    check(&place, &db, true);
    assert_eq!(initialize(&db), Ok(false));
    assert_eq!(db.read(|snap| snap.get(b"foreign", b"k")).expect("read").0, Some(b"v".to_vec()));
    db.write(|tx| tx.delete(b"foreign", b"k")).expect("the tree is emptied");
    check(&place, &db, true);
    assert_eq!(initialize(&db), Ok(false));
    assert!(db.read(|snap| snap.made(b"foreign")).expect("read").0.is_some());
    assert_eq!(db.read(|snap| snap.made(b"meta")).expect("read").0, None);
}

// holds: use.initialize
#[test]
fn even_a_cursor_tree_alone_prevents_initialization() {
    let place = Place::new("cursor-alone");
    let db = Db::open(place.path()).expect("it opens");
    let at = db.committed();
    db.write(|tx| tx.advance(b"reader", None, at)).expect("a cursor");
    check(&place, &db, true);
    db.write(|tx| tx.end_cursor(b"reader", at)).expect("the cursor tree is emptied");
    check(&place, &db, true);
    assert_eq!(initialize(&db), Ok(false));
}

// holds: use.initialize
#[test]
fn the_snapshot_does_not_walk_a_catalog_with_many_leaves() {
    let place = Place::new("many-names");
    let db = Db::open(place.path()).expect("it opens");
    db.write(|tx| {
        for n in 0..256 {
            tx.put(format!("foreign-{n}").as_bytes(), b"k", b"v")?;
        }
        Ok::<_, Error>(())
    })
    .expect("the catalog grows past one page");
    check(&place, &db, true);
    drop(db);
    // The checkpoint now has all the names. After the drop, a read-only open must use the replayed answer.
    let db = Db::open(place.path()).expect("it reopens");
    check(&place, &db, true);
    db.write(|tx| {
        for n in 0..256 {
            assert!(tx.drop_tree(format!("foreign-{n}").as_bytes())?);
        }
        Ok::<_, Error>(())
    })
    .expect("only the epoch history remains");
    check(&place, &db, false);
}
