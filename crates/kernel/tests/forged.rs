//! Pages that are whole and that no writer laid, and what is answered of them.
//!
//! A checksum is not a seal: whoever can write the file can make every page come to its own, and each parent say what its
//! child is. What such a file is asked is `hardwood_checks::files`'s, which holds that nothing panics. Here is what three
//! of them are answered, where an answer that is no panic is still wrong: a branch that leads nowhere, which a search
//! would take for a tree without the key; rows and names out of order, which end no list; and pages named over and over,
//! which a walk would go through for years.

use std::cell::RefCell;
use std::ops::Bound;
use std::rc::Rc;

use hardwood_format::branch::{self, Child};
use hardwood_format::catalog::{Entry, Field, Layout};
use hardwood_format::file::Header;
use hardwood_format::hash::Blake3;
use hardwood_format::leaf::{self, Cell, Part, Spill};
use hardwood_format::seq::Seq;
use hardwood_format::space::{self, Before, Change};
use hardwood_format::{Malformed, PageNumber};
use hardwood_kernel::store::Store;
use hardwood_kernel::system::{Fault, File};
use hardwood_kernel::tree::{At, Db, Error, Range, lift};
use hardwood_sim::{Call, Sim};

const PAGE: usize = 4096;
const STAMP: Seq = Seq::new(1, 5);
const ALL: Range = (Bound::Unbounded, Bound::Unbounded);
const LAYOUT: Layout = Layout { sum: Some(Field { at: 0, width: 1 }), least_and_greatest: None };
const NO_TREE: Error = Error::NotTheTree(Malformed::Reserved);

/// The commit before [`STAMP`], which a change is asked since.
const BEFORE: Seq = Seq::new(1, 4);

/// A file laid a page at a time, each by the format's own writer, so each comes to its checksum.
struct Forged(Vec<u8>);

impl Forged {
    fn new() -> Forged {
        let mut file = vec![0; PAGE];
        let header = Header::new(PAGE as u32, *b"a database's own").expect("it is a header").to_bytes();
        file[..header.len()].copy_from_slice(&header);
        Forged(file)
    }

    /// Lay the next page by `lay`, which gives the checksum it carries: what a parent says of it, with `count` keys.
    fn page(&mut self, stamp: Seq, count: u64, lay: impl FnOnce(&mut [u8]) -> u32) -> Child {
        let at = self.0.len();
        self.0.resize(at + PAGE, 0);
        let checksum = lay(&mut self.0[at..]);
        let page = PageNumber::new((at / PAGE) as u64).expect("a page");
        Child { page, checksum, stamp, interval: BEFORE, count, hash: [0; 16] }
    }

    fn leaf(&mut self, rows: &[(&[u8], &[u8])]) -> Child {
        self.leaf_of(STAMP, rows)
    }

    /// A leaf of `rows`, which its parent says the content hash of.
    fn leaf_of(&mut self, stamp: Seq, rows: &[(&[u8], &[u8])]) -> Child {
        let hash = rows.iter().fold(0u128, |hash, (key, value)| hash.wrapping_add(lift(key, value)));
        let leaf = self.page(stamp, rows.len() as u64, |page| {
            let mut writer = leaf::Writer::new(page, stamp, &[]).expect("a page holds it");
            for (key, value) in rows {
                writer.push(&Cell { key: Part::whole(key), value: Part::whole(value) }).expect("there is room");
            }
            writer.finish()
        });
        Child { hash: hash.to_le_bytes(), ..leaf }
    }

    /// A branch with an entry for each of `under`, each under a separator of its place, which says what they say
    /// summed.
    fn branch(&mut self, under: &[Child], summary: &[u8]) -> Child {
        let count = under.iter().fold(0u64, |count, child| count.wrapping_add(child.count));
        let hash = under.iter().fold(0u128, |hash, child| hash.wrapping_add(u128::from_le_bytes(child.hash)));
        let branch = self.page(STAMP, count, |page| {
            let mut writer = branch::Writer::new(page, STAMP, &[], summary.len() as u8).expect("a page holds it");
            for (nth, child) in (0u8..).zip(under) {
                let separator = if nth == 0 { vec![] } else { vec![nth] };
                let entry = branch::Entry { key: Part::whole(&separator), child: *child, summary };
                writer.push(&entry).expect("there is room");
            }
            writer.finish()
        });
        Child { hash: hash.to_le_bytes(), ..branch }
    }

    /// The database whose one tree, `t`, is `root` of so many levels.
    fn with(mut self, root: Child, height: u8, layout: Layout) -> Db<Sim> {
        let summary = vec![0; layout.summary()];
        let entry = Entry {
            root: Some((root.page, root.checksum, root.stamp)),
            swapped: Seq::NONE,
            height,
            // No entry says that a tree with a root has no keys.
            count: root.count.max(1),
            hash: root.hash,
            created: STAMP,
            layout,
            summary: &summary,
        };
        let mut value = vec![0; entry.bytes()];
        entry.write(&mut value).expect("it fits");
        let catalog = self.leaf(&[(b"t", &value)]);
        self.of(catalog, 1)
    }

    /// The database whose catalog is a branch over two leaves of names, the second of names from `b` on.
    fn of_names(mut self, (one, other): (Child, Child)) -> Db<Sim> {
        let hash = u128::from_le_bytes(one.hash).wrapping_add(u128::from_le_bytes(other.hash));
        let catalog = self.page(STAMP, one.count + other.count, |page| {
            let mut writer = branch::Writer::new(page, STAMP, &[], 0).expect("a page holds it");
            for (separator, child) in [(&b""[..], one), (b"b", other)] {
                let entry = branch::Entry { key: Part::whole(separator), child, summary: &[] };
                writer.push(&entry).expect("there is room");
            }
            writer.finish()
        });
        self.of(Child { hash: hash.to_le_bytes(), ..catalog }, 2)
    }

    /// The database whose catalog is `root`.
    fn of(self, root: Child, height: u8) -> Db<Sim> {
        let mut file = Sim::new();
        file.grow(self.0.len() as u64).expect("there is room");
        file.write(0, &self.0).expect("it is written");
        let mut db = Db::open(file).expect("it is a data file");
        db.store_mut().given_out((self.0.len() / PAGE) as u64).expect("the file has them");
        db.follow(STAMP, Some((root, height)), None).expect("no write is open");
        db
    }
}

/// What each thing a tree is asked answers, by name: every read, and every write into memory, which reads the tree as any
/// does and publishes nothing. Each is asked of a database of its own, as nothing read before it has been.
fn asked(made: &dyn Fn() -> Db<Sim>, range: &Range) -> Vec<(&'static str, Result<String, Error>)> {
    fn said<T: std::fmt::Debug>(answer: Result<T, Error>) -> Result<String, Error> {
        answer.map(|answer| format!("{answer:?}"))
    }
    let written = |db: &mut Db<Sim>| db.begin_in_memory(STAMP).expect("it begins");
    type Ask<'a> = (&'static str, Box<dyn Fn(&mut Db<Sim>) -> Result<String, Error> + 'a>);
    let asks: Vec<Ask<'_>> = vec![
        ("verify", Box::new(|db| said(db.verify(Seq::NONE)))),
        ("get", Box::new(|db| said(db.get(At::Newest, b"t", b"k")))),
        ("get of many", Box::new(|db| said(db.get_many_with(At::Newest, b"t", &[b"a", b"k"], &mut |_, _| {})))),
        ("scan", Box::new(|db| said(db.scan(At::Newest, b"t", range, false, usize::MAX).map(|rows| rows.len())))),
        ("scan back", Box::new(|db| said(db.scan(At::Newest, b"t", range, true, usize::MAX).map(|rows| rows.len())))),
        ("count", Box::new(|db| said(db.count(At::Newest, b"t", range)))),
        ("sum", Box::new(|db| said(db.sum(At::Newest, b"t", range)))),
        ("changed", Box::new(|db| said(db.changed_since(At::Newest, b"t", range, BEFORE)))),
        (
            "put",
            Box::new(|db| {
                written(db);
                said(db.put(b"t", b"k", b"v"))
            }),
        ),
        (
            "delete",
            Box::new(|db| {
                written(db);
                said(db.delete(b"t", b"k"))
            }),
        ),
        (
            "delete a range",
            Box::new(|db| {
                written(db);
                said(db.delete_range(b"t", range))
            }),
        ),
    ];
    asks.into_iter().map(|(name, ask)| (name, ask(&mut made()))).collect()
}

/// A branch with no entries leads to no key and is no tree's: whatever comes to one is refused, where it was once
/// answered that no key is there.
#[test]
fn a_branch_with_no_entries_is_refused_by_whatever_reads_it() {
    let range = (Bound::Included(b"a".to_vec()), Bound::Excluded(b"z".to_vec()));
    let as_root = || {
        let mut forged = Forged::new();
        let root = forged.branch(&[], &[0; 16]);
        forged.with(root, 2, LAYOUT)
    };
    let under_one = || {
        let mut forged = Forged::new();
        let empty = forged.branch(&[], &[0; 16]);
        let root = forged.branch(&[empty], &[0; 16]);
        forged.with(root, 3, LAYOUT)
    };
    for (which, made) in [("the root", &as_root as &dyn Fn() -> Db<Sim>), ("under the root", &under_one)] {
        for (asked, answer) in asked(made, &range) {
            assert_eq!(answer, Err(NO_TREE), "{which}, {asked}");
        }
    }
}

/// Rows out of order end a list, whichever way it goes, and so do names.
#[test]
fn rows_and_names_out_of_order_are_refused() {
    // Each leaf is in order, and the second is of keys before the first's.
    let rows = || {
        let mut forged = Forged::new();
        let (one, other) = (forged.leaf(&[(b"m", b"1"), (b"n", b"2")]), forged.leaf(&[(b"b", b"3"), (b"c", b"4")]));
        let root = forged.branch(&[one, other], &[]);
        forged.with(root, 2, Layout::default())
    };
    for backward in [false, true] {
        assert_eq!(rows().scan(At::Newest, b"t", &ALL, backward, usize::MAX), Err(NO_TREE), "backward {backward}");
        let two = rows().scan(At::Newest, b"t", &ALL, backward, 2).expect("it asks for no more than are in order");
        assert_eq!(two.len(), 2);
    }
    // The same name twice, as two pages name one leaf.
    let mut forged = Forged::new();
    let named = forged.leaf(&[(b"a", b""), (b"b", b"")]);
    let root = forged.branch(&[named, named], &[]);
    assert_eq!(forged.of(root, 2).trees(At::Newest), Err(NO_TREE));
    // A leaf of one key named twice: the key, and the name, given again right after itself, which is no more in order
    // than one before it.
    let twice = || {
        let mut forged = Forged::new();
        let once = forged.leaf(&[(b"a", b"1")]);
        let root = forged.branch(&[once, once], &[]);
        (forged, root)
    };
    for backward in [false, true] {
        let (forged, root) = twice();
        let answer = forged.with(root, 2, Layout::default()).scan(At::Newest, b"t", &ALL, backward, usize::MAX);
        assert_eq!(answer, Err(NO_TREE), "a key twice, backward {backward}");
    }
    let (forged, root) = twice();
    assert_eq!(forged.of(root, 2).trees(At::Newest), Err(NO_TREE), "a name twice");
    // Two otherwise valid empty trees on separate catalog leaves, the second name out of order.
    let empty = [0; Entry::FIXED];
    for name in [b"a", b"b"] {
        let mut forged = Forged::new();
        let names = (forged.leaf(&[(b"b", &empty)]), forged.leaf(&[(name, &empty)]));
        assert_eq!(forged.of_names(names).verify(Seq::NONE), Err(NO_TREE));
    }
}

/// A leaf with no rows under branches that each name the one below thirty times over: nothing is out of order, for there
/// is nothing, and eight of them would be walked for years. Whatever goes through a tree ends once it
/// has gone into more pages than the file has. There are four here, so that a walk with no end of its own is seen to
/// answer, and not only to be slow.
#[test]
fn pages_named_over_and_over_are_refused_by_every_walk() {
    let tower = |summary: &[u8], layout: Layout, over: u8| {
        let mut forged = Forged::new();
        // It is no newer than what a change is asked since, so that the change is looked for under every branch.
        let mut below = forged.leaf_of(BEFORE, &[]);
        for _ in 0..over {
            below = forged.branch(&[below; 30], summary);
        }
        (forged, below, over + 1, layout)
    };
    let tree = || {
        let (forged, root, height, layout) = tower(&[0; 16], LAYOUT, 4);
        forged.with(root, height, layout)
    };
    // A get, a put and a delete go down to one key. A count and a sum go down both edges of a range and nowhere else,
    // and here the edges are the same pages twice, which is more than the file has.
    let range = (Bound::Included(vec![0]), Bound::Excluded(vec![29, 0]));
    for (asked, answer) in asked(&tree, &range) {
        match asked {
            "get" | "get of many" | "put" | "delete" => assert!(answer.is_ok(), "{asked}: {answer:?}"),
            _ => assert_eq!(answer, Err(NO_TREE), "{asked}"),
        }
    }
    // A commit goes through what the write left of the commit before, and through what it spilled, which it tells by the
    // stamp: the first is gone into where the write read it, and the second wherever the number is the write's.
    let last = (Bound::Excluded(vec![28, 29]), Bound::Unbounded);
    for (which, seq) in [("after it", Seq::new(1, 6)), ("stamped as the write", STAMP)] {
        for range in [false, true] {
            let mut db = tree();
            db.begin_as(seq).expect("it begins");
            match range {
                true => drop(db.delete_range(b"t", &last).expect("the last child has no more pages than the file")),
                false => drop(db.put(b"t", b"k", b"v").expect("it goes one way down")),
            }
            assert_eq!(db.commit(), Err(NO_TREE), "{which}, a range: {range}");
        }
    }
    // The catalog is walked as a tree is, for its names and for whether they changed.
    let catalog = || {
        let (forged, root, height, _) = tower(&[], Layout::default(), 4);
        forged.of(root, height)
    };
    assert_eq!(catalog().trees(At::Newest), Err(NO_TREE));
    assert_eq!(catalog().verify(Seq::NONE), Err(NO_TREE));
    assert_eq!(catalog().names_changed_since(At::Newest, &ALL, BEFORE), Err(NO_TREE));
}

/// What a page says it has under it may come to more than a number holds. It is added up all the same, and wraps: no
/// answer about such a file is wrong, and a build that checks its sums is not stopped by one.
#[test]
fn counts_and_sums_past_what_a_number_holds_are_added_up() {
    let made = || {
        let mut forged = Forged::new();
        let leaf = forged.leaf(&[(b"k", b"v")]);
        let many = Child { count: u64::MAX - 1, hash: [0xFF; 16], ..leaf };
        let inner = forged.branch(&[many, many, many, leaf], &[0xFF; 16]);
        let root = forged.branch(&[inner, Child { count: u64::MAX, ..inner }, inner], &[0xFF; 16]);
        forged.with(root, 3, LAYOUT)
    };
    let of = |range: &Range| asked(&made, range).into_iter().collect::<std::collections::BTreeMap<_, _>>();
    // Three of two less than what a number holds one past, and one; that, one less than it, and that again.
    let inner = 3u64.wrapping_mul(u64::MAX - 1).wrapping_add(1);
    let all = inner.wrapping_add(u64::MAX).wrapping_add(inner);
    assert_eq!(of(&ALL)["count"], Ok(all.to_string()));
    for range in
        [ALL, (Bound::Included(vec![0]), Bound::Excluded(vec![3, 0])), (Bound::Excluded(vec![1]), Bound::Unbounded)]
    {
        let answers = of(&range);
        for asked in ["get", "get of many", "count", "sum", "changed", "put", "delete", "delete a range"] {
            assert!(answers[asked].is_ok(), "{asked} of {range:?}: {:?}", answers[asked]);
        }
        assert_eq!(answers["count"], answers["delete a range"], "{range:?}");
    }
    // And over a write in memory, whose nodes say what is under them by adding up what their pages say.
    let mut db = made();
    db.begin_in_memory(STAMP).expect("it begins");
    assert_eq!(db.put(b"t", b"k", b"w"), Ok(true));
    assert!(db.count(At::Writing, b"t", &ALL).is_ok() && db.content_hash(At::Writing, b"t").is_ok());
    assert!(db.sum(At::Writing, b"t", &ALL).is_ok());
}

/// A page of the space's chain that names itself as the one before it: it carries its own checksum twice, once as what it
/// comes to and once as what the page before it does. What a sum comes to with one bit more is what it came to with the
/// same bits changed whatever else it is of, so the checksum is thirty-two equations in as many bits. They have an answer
/// for half of what else the page may say, here its `end`, since a CRC32C keeps whether the bits it is of are even.
fn before_itself(end: u64) -> Option<Vec<u8>> {
    let named = |checksum: u32| {
        let mut page = vec![0; PAGE];
        let before = Before { page: PageNumber::new(1).expect("a page"), checksum, stamp: STAMP };
        let carries = space::write(&mut page, STAMP, Some(before), &Change { end, ..Change::default() });
        (carries.expect("it is a page of a chain"), page)
    };
    let none = named(0).0;
    // Each row is what a bit of the name changes of the sum and of the name together, and which bit it is.
    let (mut left, mut name) = (none, 0);
    let mut rows: Vec<(u32, u32)> = (0..32).map(|bit| (named(1 << bit).0 ^ none ^ (1 << bit), 1 << bit)).collect();
    for bit in 0..32 {
        let Some(at) = rows.iter().position(|(changes, _)| changes >> bit & 1 == 1) else {
            continue;
        };
        let (changes, bits) = rows.swap_remove(at);
        for row in rows.iter_mut().filter(|row| row.0 >> bit & 1 == 1) {
            *row = (row.0 ^ changes, row.1 ^ bits);
        }
        if left >> bit & 1 == 1 {
            (left, name) = (left ^ changes, name ^ bits);
        }
    }
    let (carries, page) = named(name);
    (carries == name).then_some(page)
}

/// A chain says how many pages it is, and goes back from its newest. One that names itself is as many as it says, so it
/// is refused before it is read if that is more than the file has.
#[test]
fn a_chain_that_names_itself_is_no_longer_than_the_file() {
    let page = [2, 3].into_iter().find_map(before_itself).expect("one of them has an answer");
    let mut forged = Forged::new();
    forged.0.extend_from_slice(&page);
    let mut file = Sim::new();
    file.grow(forged.0.len() as u64).expect("there is room");
    file.write(0, &forged.0).expect("it is written");
    let mut db = Db::open(file).expect("it is a data file");
    let chain = |pages: u64| Spill {
        len: pages * PAGE as u64,
        page: PageNumber::new(1).expect("a page"),
        hash: Blake3::of(&page),
        head: false,
    };
    let mut reads = |pages: u64| {
        db.store_mut().file_mut().forget_log();
        assert_eq!(db.adopt_space(chain(pages)), Err(NO_TREE), "{pages} pages");
        db.store().file().asked(Call::CopyOut).0
    };
    // The file has two pages. Of two it is read twice over, each time what its name says, and is then longer than it said.
    assert_eq!(reads(2), 2, "it names itself");
    assert_eq!(reads(3), 0, "nothing of it is read");
}

/// A tree that is sound, and a catalog of two leaves under a branch, which are all the pages the file has but its header:
/// a walk of all of them is as many pages as there are, and any count left over from another is more.
fn filled() -> Db<Sim> {
    let mut forged = Forged::new();
    let one = forged.leaf(&[(b"\0a", b"1"), (b"\0b", b"2")]);
    let other = forged.leaf(&[(b"\x01", b"3"), (b"\x02", b"4")]);
    let root = forged.branch(&[one, other], &[]);
    let entry = |root: Option<Child>| {
        let entry = Entry {
            root: root.map(|root| (root.page, root.checksum, root.stamp)),
            swapped: Seq::NONE,
            height: if root.is_some() { 2 } else { 0 },
            count: root.map_or(0, |root| root.count),
            hash: root.map_or([0; 16], |root| root.hash),
            created: STAMP,
            layout: Layout::default(),
            summary: &[],
        };
        let mut value = vec![0; entry.bytes()];
        entry.write(&mut value).expect("it fits");
        value
    };
    let (none, t) = (entry(None), entry(Some(root)));
    let names = (forged.leaf(&[(b"a", &none)]), forged.leaf(&[(b"t", &t)]));
    forged.of_names(names)
}

/// Each thing asked of a tree, after each other, and then twenty times in a row, answers as it did the first time: what
/// one walk went into is not counted against the next.
#[test]
fn each_walk_is_counted_from_its_beginning() {
    let names = (Bound::Included(b"t".to_vec()), Bound::Included(b"t".to_vec()));
    let mut write = 6;
    type Ask = fn(&mut Db<Sim>, &mut u32, &Range) -> Result<String, Error>;
    let asks: [(&str, Ask); 8] = [
        ("verify", |db, _, _| Ok(format!("{:?}", db.verify(Seq::NONE)?))),
        ("trees", |db, _, _| Ok(format!("{:?}", db.trees(At::Newest)?))),
        ("scan", |db, _, _| Ok(format!("{:?}", db.scan(At::Newest, b"t", &ALL, false, usize::MAX)?))),
        ("count", |db, _, range| Ok(format!("{:?}", db.count(At::Newest, b"t", range)?))),
        ("changed", |db, _, _| Ok(format!("{:?}", db.changed_since(At::Newest, b"t", &ALL, BEFORE)?))),
        ("names changed", |db, _, names| Ok(format!("{:?}", db.names_changed_since(At::Newest, names, BEFORE)?))),
        ("delete a range", |db, write, _| {
            *write += 1;
            db.begin_as(Seq::new(1, *write))?;
            let gone = db.delete_range(b"t", &(Bound::Included(vec![0, 9]), Bound::Excluded(vec![1, 9])))?;
            db.commit()?;
            Ok(format!("{gone:?}"))
        }),
        ("commit", |db, write, _| {
            *write += 1;
            db.begin_as(Seq::new(1, *write))?;
            db.put(b"t", &[0, b'c'], &write.to_le_bytes())?;
            Ok(format!("{:?}", db.commit().map(|_| ())?))
        }),
    ];
    let range = (Bound::Excluded(vec![0, b'a']), Bound::Excluded(vec![1, 9]));
    let argument = |asked: &str| if asked == "names changed" { names.clone() } else { range.clone() };
    for (first, before) in &asks {
        for (then, ask) in &asks {
            let mut db = filled();
            before(&mut db, &mut write, &argument(first)).expect("it answers");
            let once = ask(&mut filled(), &mut 6, &argument(then));
            assert!(once.is_ok(), "{then}: {once:?}");
            for n in 0..20 {
                let again = ask(&mut db, &mut write, &argument(then));
                // A write changes what the next is asked of: that it answers at all is what is held of it.
                assert!(again.is_ok(), "{then} the {n}th time after {first}: {again:?}");
                if !["delete a range", "commit"].contains(then) && !["delete a range", "commit"].contains(first) {
                    assert_eq!(again, once, "{then} the {n}th time after {first}");
                }
            }
        }
    }
}

/// A file another process changes, as the reading store sees it.
#[derive(Clone)]
struct Changing(Rc<RefCell<Vec<u8>>>);

impl File for Changing {
    fn len(&self) -> u64 {
        self.0.borrow().len() as u64
    }
    fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
        let at = usize::try_from(at).expect("it fits");
        into.copy_from_slice(&self.0.borrow()[at..at + into.len()]);
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), Fault> {
        unreachable!("it is read")
    }
    fn grow(&mut self, _: u64) -> Result<(), Fault> {
        unreachable!("it is read")
    }
    fn sync(&mut self) -> Result<(), Fault> {
        unreachable!("it is read")
    }
}

/// A page the store has summed once is not summed again where its parent names it as it was: what it carries and its
/// stamp are compared, and it is held to its structure as it was. A branch written over since with no entries, and the
/// rest as it was, is still refused by whatever reads it, where a get once took it for a page without the key.
#[test]
fn a_branch_that_has_no_entries_since_it_was_believed_is_refused() {
    let mut forged = Forged::new();
    let (one, other) = (forged.leaf(&[(b"\0a", b"1")]), forged.leaf(&[(b"\x01", b"2")]));
    let root = forged.branch(&[one, other], &[]);
    let db = forged.with(Child { count: 2, ..root }, 2, Layout::default());
    let mut bytes = vec![0; usize::try_from(db.store().file().len()).expect("it fits")];
    db.store().file().copy_out(0, &mut bytes).expect("it is read");
    // The catalog is a leaf, laid last.
    let catalog = PageNumber::new((bytes.len() / PAGE - 1) as u64).expect("a page");
    let file = Changing(Rc::new(RefCell::new(bytes)));
    let store = Rc::new(Store::reading(file.clone()).expect("it is a data file"));
    let reader = || {
        let mut db = Db::shared(Rc::clone(&store));
        db.follow_root_to_read(STAMP, Some((catalog, 1))).expect("its root is as it says");
        db
    };
    assert_eq!(reader().get(At::Newest, b"t", b"\0a"), Ok(Some(b"1".to_vec())), "it is believed");
    file.0.borrow_mut()[root.page.get() as usize * PAGE + 2..][..2].copy_from_slice(&[0, 0]);
    let range = (Bound::Included(b"\0a".to_vec()), Bound::Unbounded);
    assert_eq!(reader().get(At::Newest, b"t", b"\0a"), Err(NO_TREE));
    assert_eq!(reader().get_many_with(At::Newest, b"t", &[&b"\0a"[..], b"\x01"], &mut |_, _| {}), Err(NO_TREE));
    assert_eq!(reader().scan(At::Newest, b"t", &range, false, usize::MAX), Err(NO_TREE));
    assert_eq!(reader().count(At::Newest, b"t", &range), Err(NO_TREE));
}

/// What a verify reads of values that lie in pages of their own is counted with the pages it walks: rows that each name
/// the same value are more pages than the file has.
#[test]
fn a_value_named_by_many_rows_is_read_no_more_than_the_file_has() {
    let value = vec![7; 2 * PAGE];
    let made = |rows: u8| {
        let mut forged = Forged::new();
        let at = forged.0.len();
        forged.0.extend_from_slice(&value);
        let spill = Spill {
            len: value.len() as u64,
            page: PageNumber::new((at / PAGE) as u64).expect("a page"),
            hash: Blake3::of(&value),
            head: false,
        };
        let leaf = forged.page(STAMP, u64::from(rows), |page| {
            let mut writer = leaf::Writer::new(page, STAMP, &[]).expect("a page holds it");
            for n in 0..rows {
                let value = Part { here: &[], rest: Some(spill) };
                writer.push(&Cell { key: Part::whole(&[n]), value }).expect("there is room");
            }
            writer.finish()
        });
        let hash = (0..rows).fold(0u128, |hash, n| hash.wrapping_add(lift(&[n], &value)));
        forged.with(Child { hash: hash.to_le_bytes(), ..leaf }, 1, Layout::default())
    };
    // The file is its header, the value's two pages, the leaf and the catalog.
    assert_eq!(made(1).verify(Seq::NONE), Ok(()));
    assert_eq!(made(2).verify(Seq::NONE), Err(NO_TREE));
}

/// A commit over pages named over and over: what it spilled, which it goes through where a page has its number, and
/// what it stopped using, which it goes through where it read the page. Six levels of sixty would take hours each
/// without the walk's end, so that is what a commit without it is seen to do. Of a build without checks: one with them
/// finds what a commit stopped using twice and holds the two to be the same, which on such pages they need not be.
#[cfg(not(debug_assertions))]
#[test]
fn a_commit_over_pages_named_over_and_over_ends() {
    let tower = |stamp: Seq| {
        let mut forged = Forged::new();
        // Full, so that nothing is joined to the leaf, and each branch more than half full: what is joined is laid in
        // order with its neighbour, which here is the same page.
        let rows: [(&[u8], &[u8]); 3] = [(b"\0\x01", &[1; 1000]), (b"\0\x02", &[1; 1000]), (b"\0\x03", &[1; 1000])];
        let mut below = forged.leaf_of(BEFORE, &rows);
        for _ in 0..6 {
            let child = below;
            below = forged.page(stamp, 60u64.wrapping_mul(child.count), |page| {
                let mut writer = branch::Writer::new(page, stamp, &[], 0).expect("a page holds it");
                for nth in 0u8..60 {
                    let separator = if nth == 0 { vec![] } else { vec![nth] };
                    writer.push(&branch::Entry { key: Part::whole(&separator), child, summary: &[] }).expect("room");
                }
                writer.finish()
            });
            below.hash = u128::from_le_bytes(child.hash).wrapping_mul(60).to_le_bytes();
        }
        forged.with(below, 7, Layout::default())
    };
    let write = Seq::new(1, 6);
    // Each write goes down the first entry, where the keys below every separator are.
    let mut spilled = tower(write);
    spilled.begin_as(write).expect("it begins");
    assert_eq!(spilled.put(b"t", b"\0", b"v"), Ok(false));
    assert_eq!(spilled.commit(), Err(NO_TREE));
    let mut left = tower(STAMP);
    left.begin_as(write).expect("it begins");
    assert_eq!(left.delete_range(b"t", &(Bound::Included(vec![0, 2]), Bound::Unbounded)), Ok(60u64.pow(6) * 3 - 1));
    assert_eq!(left.commit(), Err(NO_TREE));
}
