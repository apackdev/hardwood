//! What a read costs, over trees drawn from a seed, and that it answers what the rows answer: a read of rows that lie
//! in their pages turns none into rows, a leaf held whole before is read by parts, and keys asked for together are
//! answered in one descent.
//!
//! The kernel's own tests of these (`in_place.rs`, `by_parts.rs`, `many.rs`) are each of one tree. Here the trees
//! differ in how long their keys and values are, whether some lie elsewhere, and in what was put and deleted over
//! several commits. What a read may cost is worked out from the data file, whose pages are read by the walk of this
//! crate (`walk::spans`) and not by the tree: the pages on a key's path, and what of a leaf a search of it looks at.
//!
//! It is a binary of its own because it counts what is asked of the allocator.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use hardwood_checks::Drawn;
use hardwood_checks::walk::{self, Span};
use hardwood_format::leaf::Leaf;
use hardwood_kernel::commit::{Error, Hold, Reader};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::store::KEEPS;
use hardwood_kernel::system::{File, System};
use hardwood_kernel::tree::{self, At, Field, Layout, Range};
use hardwood_measure::heap::Counting;
use hardwood_sim::machine::{Machine, Name, Process};

#[global_allocator]
static HEAP: Counting = Counting;

const WHICH: [u8; 16] = *b"what a read does";
const PAGE: u32 = 4096;
const TREE: &[u8] = b"t";
const LAYOUT: Layout =
    Layout { sum: Some(Field { at: 0, width: 8 }), least_and_greatest: Some(Field { at: 8, width: 8 }) };

type Rows = BTreeMap<Vec<u8>, Vec<u8>>;
type Db = tree::Db<<Process as System>::File>;

/// What the keys and the values of a tree are like.
struct Shape {
    /// What every key begins with.
    prefix: Vec<u8>,
    /// How many rows' keys one after another share what comes after that.
    together: u64,
    /// A value is of fewer bytes than this past its first sixteen.
    most: u64,
    /// Whether some keys and some values go on past what a cell holds.
    elsewhere: bool,
    /// The keys are of the numbers below this: those of even number are there at first.
    numbers: u64,
}

impl Shape {
    fn drawn(from: &mut Drawn) -> Shape {
        let (most, numbers) = [(8, 60_000), (120, 24_000), (400, 12_000), (900, 8_000)][from.below(4) as usize];
        Shape {
            prefix: vec![b'p'; from.below(40) as usize],
            together: [16, 300, 5_000][from.below(3) as usize],
            most,
            elsewhere: from.once_in(3),
            numbers,
        }
    }

    fn long_key(&self, n: u64) -> bool {
        self.elsewhere && n.is_multiple_of(211)
    }

    fn key(&self, n: u64) -> Vec<u8> {
        let mut key = self.prefix.clone();
        key.extend(format!("{:05}/{n:06}", n / self.together).into_bytes());
        if self.long_key(n) {
            key.extend([b'x'; 1_200]);
            key.extend(n.to_be_bytes());
        }
        key
    }

    fn value(&self, n: u64, with: u64) -> Vec<u8> {
        let mut drawn = Drawn::new(n.wrapping_mul(1_000_003) ^ with);
        let mut value = (drawn.number() >> 8).to_be_bytes().to_vec();
        value.extend(drawn.number().to_be_bytes());
        let len = if self.elsewhere && n.is_multiple_of(53) { 3_000 } else { drawn.below(self.most) };
        value.extend(vec![with as u8; len as usize]);
        value
    }
}

/// A tree drawn from a seed as its commits left it, and its pages as the data file has them.
struct Made {
    machine: Machine,
    hold: Hold<Process>,
    shape: Shape,
    rows: Rows,
    pages: Vec<Span>,
    /// How many pages of the catalog a search of it goes into.
    catalog: u64,
}

impl Made {
    fn of(drawn: &mut Drawn) -> Made {
        let shape = Shape::drawn(drawn);
        let machine = Machine::new();
        let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
        let mut rows: Rows = (0..shape.numbers).step_by(2).map(|n| (shape.key(n), shape.value(n, 0))).collect();
        hold.transact(|db| {
            db.create_tree(TREE, LAYOUT)?;
            rows.iter().try_for_each(|(key, value)| db.put(TREE, key, value).map(|_| ()))
        })
        .expect("it is committed");
        for with in 1..=drawn.below(4) {
            // Rows put, put over and deleted anywhere, and one run of neighbours deleted, so that leaves join.
            let from = drawn.below(shape.numbers);
            let some: Vec<(u64, bool)> = (0..200)
                .map(|_| (drawn.below(shape.numbers), drawn.once_in(2)))
                .chain((from..(from + 300).min(shape.numbers)).map(|n| (n, false)))
                .collect();
            hold.transact(|db| {
                for (n, put) in &some {
                    let key = shape.key(*n);
                    if *put {
                        db.put(TREE, &key, &shape.value(*n, with))?;
                    } else {
                        db.delete(TREE, &key)?;
                    }
                }
                Ok(())
            })
            .expect("it is committed");
            for (n, put) in some {
                if put {
                    rows.insert(shape.key(n), shape.value(n, with));
                } else {
                    rows.remove(&shape.key(n));
                }
            }
        }
        let root = hold.tree().root(At::Newest).expect("a root is said").expect("there is a tree");
        let data = machine.bytes(Name::Data).expect("it is there");
        let pages = walk::spans(&data, Some((root.child, root.height)), TREE)
            .unwrap_or_else(|why| panic!("{why}"))
            .expect("the tree is there")
            .pages;
        Made { machine, hold, shape, rows, pages, catalog: u64::from(root.height) }
    }

    /// A key that is there or is not: any number's.
    fn key(&self, drawn: &mut Drawn) -> Vec<u8> {
        self.shape.key(drawn.below(self.shape.numbers))
    }

    /// The pages on the path to `key`: those the branches over them say cover it.
    fn path(&self, key: &[u8]) -> impl Iterator<Item = &Span> {
        self.pages
            .iter()
            .filter(move |page| page.from.as_slice() <= key && page.to.as_ref().is_none_or(|to| key < to.as_slice()))
    }

    fn leaves(&self) -> Vec<&Span> {
        self.pages.iter().filter(|page| page.level == 1).collect()
    }

    /// The bytes of the page at `number`, as the data file has them in `data`.
    fn page<'d>(data: &'d [u8], number: u64) -> &'d [u8] {
        &data[number as usize * PAGE as usize..][..PAGE as usize]
    }

    /// Every row got, in order, each held to the rows: after it the reader has held every leaf whole, and keeps the
    /// last of them.
    fn pass(&self, db: &mut Db) -> Result<(), tree::Error> {
        for (key, value) in &self.rows {
            assert!(db.get(At::Newest, TREE, key)?.as_ref() == Some(value), "a row in order");
        }
        Ok(())
    }
}

fn within(range: &Range, key: &[u8]) -> bool {
    let after = match &range.0 {
        Bound::Included(start) => key >= start.as_slice(),
        Bound::Excluded(start) => key > start.as_slice(),
        Bound::Unbounded => true,
    };
    let before = match &range.1 {
        Bound::Included(end) => key <= end.as_slice(),
        Bound::Excluded(end) => key < end.as_slice(),
        Bound::Unbounded => true,
    };
    after && before
}

fn bounded(range: &Range) -> impl Iterator<Item = &Vec<u8>> {
    [&range.0, &range.1].into_iter().filter_map(|bound| match bound {
        Bound::Included(key) | Bound::Excluded(key) => Some(key),
        Bound::Unbounded => None,
    })
}

fn field(value: &[u8], at: usize) -> u128 {
    u128::from(u64::from_be_bytes(value[at..at + 8].try_into().expect("eight bytes")))
}

/// What came of the reads of every seed.
#[derive(Debug, Default)]
struct Came {
    reads: u64,
    /// Counts and summaries of ranges with fifty pages or more between their ends.
    over_many: u64,
    /// Scans of a hundred rows or more whose asks of the allocator were counted.
    counted: u64,
}

impl Made {
    /// A range: between two keys, two that are near, or the first keys of two pages, which branches have as
    /// separators; either end taken in or left out, or none.
    fn range(&self, drawn: &mut Drawn) -> Range {
        let keys = match drawn.below(3) {
            0 => [self.key(drawn), self.key(drawn)],
            1 => {
                let from = drawn.below(self.shape.numbers);
                [self.shape.key(from), self.shape.key(from + drawn.below(300))]
            }
            _ => [0, 1].map(|_| self.pages[drawn.below(self.pages.len() as u64) as usize].from.clone()),
        };
        let [mut start, mut end] = keys;
        if start > end {
            std::mem::swap(&mut start, &mut end);
        }
        let mut bound = |key: Vec<u8>| match drawn.below(7) {
            0 => Bound::Unbounded,
            1..=3 => Bound::Included(key),
            _ => Bound::Excluded(key),
        };
        (bound(start), bound(end))
    }

    /// How many pages a count or a summary may read of a tree nothing of which is kept, and how many pages lie
    /// between its ends: it reads those its ends are in, those above them, the root, and the catalog's.
    fn ends(&self, range: &Range) -> (u64, u64) {
        let mut ends: BTreeSet<u64> = bounded(range).flat_map(|key| self.path(key)).map(|page| page.page).collect();
        ends.insert(self.pages[0].page);
        let between = self
            .pages
            .iter()
            .filter(|page| !ends.contains(&page.page) && within(range, &page.from))
            .count() as u64;
        (ends.len() as u64 + self.catalog, between)
    }

    /// Every kind of read of one range and of one key, each held to the rows and to what it may cost.
    fn reads(&self, db: &mut Db, drawn: &mut Drawn, came: &mut Came) -> Result<(), tree::Error> {
        let (range, at) = (self.range(drawn), At::Newest);
        let held: Vec<(&Vec<u8>, &Vec<u8>)> = self.rows.iter().filter(|(key, _)| within(&range, key)).collect();
        let (count, (most, between)) = (held.len() as u64, self.ends(&range));
        let sum = held.iter().fold(0u128, |sum, (_, value)| sum.wrapping_add(field(value, 0)));
        let ordered = held.iter().map(|(_, value)| field(value, 8));
        let least_and_greatest = ordered.clone().min().zip(ordered.max());
        // Each asked of a tree none of whose pages is kept, so that every page it reads is a page copied.
        for which in 0..3 {
            db.forget();
            let before = db.store().pages_read();
            match which {
                0 => assert_eq!(db.count(at, TREE, &range)?, count, "a count"),
                1 => assert_eq!(db.sum(at, TREE, &range)?, sum, "a sum"),
                _ => assert_eq!(db.least_and_greatest(at, TREE, &range)?, least_and_greatest, "the ends"),
            }
            let read = db.store().pages_read() - before;
            assert!(read <= most, "{read} pages read where the ends are in {most}, {between} between, read {which}");
            came.over_many += u64::from(between >= 50);
        }
        // A row answered is asked for as its key and its value, and its list as it grows; and a count for nothing. Each
        // is asked twice, so that the second finds kept what it keeps.
        for backward in [false, true] {
            for second in [false, true] {
                let before = HEAP.asked();
                let rows = db.scan(at, TREE, &range, backward, usize::MAX)?;
                let asked = HEAP.asked() - before;
                let mut given = rows.iter();
                let same = rows.len() == held.len()
                    && held.iter().all(|(key, value)| {
                        let row = if backward { given.next_back() } else { given.next() };
                        row.is_some_and(|(k, v)| k == *key && v == *value)
                    });
                assert!(same, "a scan of {count} rows gave {} or others, backward {backward}", rows.len());
                if second && !self.shape.elsewhere {
                    assert!(asked <= 2 * count + 24, "a scan of {count} rows asked the allocator {asked} times");
                    came.counted += u64::from(count >= 100);
                }
            }
        }
        let asked = [0, 1].map(|_| {
            let before = HEAP.asked();
            let counted = db.count(at, TREE, &range);
            let asked = HEAP.asked() - before;
            assert!(counted.is_ok_and(|counted| counted == count), "a count of pages kept");
            asked
        });
        if !self.shape.elsewhere {
            assert_eq!(asked[1], 0, "a count of {count} rows asked the allocator");
        }
        let key = self.key(drawn);
        let before_it = self.rows.range(..key.clone()).count() as u64;
        assert_eq!(db.rank(at, TREE, &key)?, before_it, "a rank");
        assert!(db.get(at, TREE, &key)?.as_ref() == self.rows.get(&key), "a get");
        let row = self.rows.iter().nth(before_it as usize).map(|(key, value)| (key.clone(), value.clone()));
        assert!(db.select(at, TREE, before_it)? == row, "a select");
        came.reads += 1;
        Ok(())
    }
}

/// A read of a tree in its pages turns none into rows, and answers as the rows do. A count and a summary of a range
/// read the pages its ends are in and those above them, and none of those between; a scan asks the allocator for the
/// keys and the values it answers and for nothing more a row, and a count for nothing.
// holds: cost.read-in-its-pages
#[test]
fn a_read_of_a_tree_in_its_pages_costs_its_ends_and_what_it_answers() {
    let mut came = Came::default();
    for seed in 0..24 {
        let mut drawn = Drawn::new(seed);
        let mut made = Made::of(&mut drawn);
        let mut reader = made.hold.read().expect("it begins");
        let turned = reader
            .read(|db| {
                let before = db.pages_as_rows();
                made.pass(db)?;
                for _ in 0..12 {
                    made.reads(db, &mut drawn, &mut came)?;
                }
                Ok(db.pages_as_rows() - before)
            })
            .unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        assert_eq!(turned, 0, "seed {seed}: pages turned into rows");
    }
    eprintln!("reads in their pages: {came:?}");
    assert!(came.reads == 288 && came.over_many >= 200 && came.counted >= 50, "{came:?}");
}

/// What came of the gets of every seed.
#[derive(Debug, Default)]
struct Parted {
    /// Of a leaf that was kept.
    kept: u64,
    /// By parts, and how many of those copied less than a quarter of a page.
    by_parts: u64,
    under_a_quarter: u64,
    /// Whole, of a leaf just read by parts.
    whole: u64,
    /// Refusals held to the whole read's: another page where the leaf was, its checksum changed, its stamp changed.
    refused: [u64; 3],
}

impl Made {
    /// The most a get of `key` by parts may copy of its leaf, whose page is `page` and begins at `from`: what is
    /// copied first, or the leaf's head if that is longer; of each cell a search of it looks at, what is copied
    /// first, or the cell to its key's end; and the cell found.
    fn parts(&self, page: &[u8], from: &[u8], key: &[u8]) -> u64 {
        let leaf = Leaf::open(page).expect("the walk read it");
        let extents: Vec<(usize, usize)> = (0..leaf.len())
            .map(|nth| leaf.extent(leaf.begins(nth).expect("a cell of it")).expect("a cell of it"))
            .collect();
        let widest = extents.iter().map(|(to_key, _)| *to_key).max().expect("no leaf is empty");
        // A search of n cells looks at as many as n has bits.
        let looks = (usize::BITS - leaf.len().leading_zeros()) as usize;
        let found = match self.rows.contains_key(key) {
            true => extents[self.rows.range(from.to_vec()..key.to_vec()).count()].1,
            false => 0,
        };
        (leaf.head().max(256) + looks * widest.max(64) + found) as u64
    }

    /// Gets of keys anywhere and of keys near the last, each held to the rows and to what it may copy.
    fn gets(&self, db: &mut Db, data: &[u8], drawn: &mut Drawn, came: &mut Parted) -> Result<(), tree::Error> {
        let leaves = self.leaves();
        let (mut last, mut near) = (None, 0);
        for _ in 0..2_000 {
            if !drawn.once_in(6) {
                near = drawn.below(self.shape.numbers);
            }
            let key = self.shape.key(near);
            let leaf = leaves[leaves.partition_point(|leaf| leaf.from <= key) - 1];
            let (pages, bytes) = (db.store().pages_read(), db.store().bytes_copied());
            assert!(db.get(At::Newest, TREE, &key)?.as_ref() == self.rows.get(&key), "the row {near}");
            let (pages, bytes) = (db.store().pages_read() - pages, db.store().bytes_copied() - bytes);
            match (pages, bytes) {
                (0, 0) => came.kept += 1,
                (0, _) => {
                    let most = self.parts(Made::page(data, leaf.page), &leaf.from, &key);
                    assert!(bytes <= most, "{bytes} bytes of a leaf by parts, where its search may look at {most}");
                    came.by_parts += 1;
                    came.under_a_quarter += u64::from(bytes < u64::from(PAGE) / 4);
                    last = Some(leaf.page);
                }
                _ => {
                    assert_eq!((pages, bytes), (1, u64::from(PAGE)), "one page, whole");
                    assert_eq!(last, Some(leaf.page), "a leaf read whole that was not just read by parts");
                    came.whole += 1;
                }
            }
        }
        Ok(())
    }

    /// A leaf neither the reader nor the hold's own tree keeps, which both have held whole, no longer what its parent
    /// names: the reader's get, which would be by parts, refuses as the tree's does, which reads pages whole.
    fn refuses(mut self, mut reader: Reader<Process>, drawn: &mut Drawn, came: &mut Parted) {
        let tree = self.hold.tree();
        for (key, value) in &self.rows {
            assert!(tree.get(At::Newest, TREE, key).expect("it reads").as_ref() == Some(value));
        }
        reader.read(|db| self.pass(db)).expect("it reads");
        let data = self.machine.bytes(Name::Data).expect("it is there");
        let leaves = self.leaves();
        let (nth, other) = (drawn.below(50) as usize, 50 + drawn.below(50) as usize);
        let number = leaves[nth].page;
        let key = self.rows.range(leaves[nth].from.clone()..).next().expect("the leaf has a row").0.clone();
        let mut page = Made::page(&data, number).to_vec();
        let change = drawn.below(3) as usize;
        match change {
            0 => page = Made::page(&data, leaves[other].page).to_vec(),
            1 => page[4 + drawn.below(4) as usize] ^= 1 << drawn.below(8),
            _ => page[8 + drawn.below(8) as usize] ^= 1 << drawn.below(8),
        }
        let mut file = self.machine.process().data().expect("it opens");
        file.write(number * u64::from(PAGE), &page).expect("it is written");
        let before = Cell::new((0, 0));
        let by_parts = reader.read(|db| {
            before.set((db.store().pages_read(), db.store().bytes_copied()));
            let got = db.get(At::Newest, TREE, &key);
            before.set((db.store().pages_read() - before.get().0, db.store().bytes_copied() - before.get().1));
            got
        });
        let whole = self.hold.tree().get(At::Newest, TREE, &key);
        let (Err(Error::Tree(by_parts)), Err(whole)) = (&by_parts, &whole) else {
            panic!("a leaf that is not its parent's, change {change}: {by_parts:?} by parts, {whole:?} whole");
        };
        assert_eq!(format!("{by_parts:?}"), format!("{whole:?}"), "change {change}");
        let (pages, bytes) = before.get();
        assert!(bytes > pages * u64::from(PAGE), "the reader began it by parts: {pages} pages, {bytes} bytes");
        came.refused[change] += 1;
    }
}

/// A get by a reader that has held its leaf whole and no longer keeps it copies what the leaf begins with, what its
/// search looks at and the cell it finds, and answers as the rows do; and it refuses a leaf that no longer begins as
/// its parent names it as a read of the whole page does.
// holds: cost.leaf-read-by-parts
#[test]
fn a_get_of_a_leaf_held_before_and_not_kept_copies_what_its_search_looks_at() {
    let (mut came, mut trees) = (Parted::default(), 0);
    for seed in 100..130 {
        let mut drawn = Drawn::new(seed);
        let mut made = Made::of(&mut drawn);
        // More leaves than are kept, with enough to spare that the first hundred are not.
        if made.leaves().len() < KEEPS + 110 {
            continue;
        }
        trees += 1;
        let data = made.machine.bytes(Name::Data).expect("it is there");
        let mut reader = made.hold.read().expect("it begins");
        reader
            .read(|db| {
                made.pass(db)?;
                made.gets(db, &data, &mut drawn, &mut came)
            })
            .unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        made.refuses(reader, &mut drawn, &mut came);
    }
    eprintln!("leaves by parts, {trees} trees: {came:?}");
    assert!(trees >= 15 && came.by_parts >= 5_000 && came.whole >= 500 && came.kept >= 500, "{trees}: {came:?}");
    assert!(came.under_a_quarter * 2 > came.by_parts, "{came:?}");
    assert!(came.refused.iter().all(|times| *times >= 3), "{came:?}");
}

impl Made {
    /// Keys in order: neighbours, keys anywhere, both, or some of them given again.
    fn list(&self, drawn: &mut Drawn) -> Vec<Vec<u8>> {
        let mut keys = Vec::new();
        for _ in 0..1 + drawn.below(4) {
            let (from, many) = (drawn.below(self.shape.numbers), 1 + drawn.below(120));
            let step = [1, 2, 37, 1_009][drawn.below(4) as usize];
            keys.extend((0..many).map(|nth| self.shape.key((from + nth * step) % self.shape.numbers)));
        }
        if drawn.once_in(3) {
            keys.extend(keys.clone().into_iter().step_by(3));
        }
        keys.sort();
        keys
    }

    /// `keys` asked for together, each answered once, in their order, as the rows answer it.
    fn together(&self, db: &mut Db, keys: &[Vec<u8>]) -> Result<(), tree::Error> {
        let mut next = 0;
        db.get_many_with(At::Newest, TREE, keys, &mut |nth, value| {
            assert_eq!(nth, next, "the keys are answered in their order, each once");
            assert!(value == self.rows.get(&keys[nth]).map(Vec::as_slice), "key {nth} of {}", keys.len());
            next += 1;
        })?;
        assert_eq!(next, keys.len(), "every key is answered");
        Ok(())
    }
}

/// Keys asked for together, in order, are each answered as a get answers it, go into each page on their paths once,
/// and copy no more than a reader in the same state copies for as many gets; and out of order they are refused, with
/// none answered and nothing read.
// holds: cost.keys-in-one-descent
#[test]
fn keys_asked_for_together_go_into_each_page_on_their_paths_once_and_copy_no_more_than_gets() {
    let (mut lists, mut shared, mut spared, mut refused) = (0, 0, 0, 0);
    for seed in 200..220 {
        let mut drawn = Drawn::new(seed);
        let mut made = Made::of(&mut drawn);
        let mut readers = [0, 1].map(|_| made.hold.read().expect("it begins"));
        for nth in 0..6 {
            let keys = made.list(&mut drawn);
            let on: BTreeSet<u64> = keys.iter().flat_map(|key| made.path(key)).map(|page| page.page).collect();
            // Both readers brought to one state: nothing kept or held before, or every leaf held and the last kept.
            let warm = nth % 2 == 0;
            let [together, alone] = [0, 1].map(|which| {
                readers[which]
                    .read(|db| {
                        db.forget();
                        if warm {
                            made.pass(db)?;
                        }
                        // The tree is found in the catalog before anything is counted.
                        db.get(At::Newest, TREE, &keys[0])?;
                        let before = (db.pages_searched(), db.store().bytes_copied());
                        if which == 0 {
                            made.together(db, &keys)?;
                        } else {
                            for key in &keys {
                                assert!(db.get(At::Newest, TREE, key)?.as_ref() == made.rows.get(key), "a get");
                            }
                        }
                        Ok((db.pages_searched() - before.0, db.store().bytes_copied() - before.1))
                    })
                    .unwrap_or_else(|error| panic!("seed {seed}, list {nth}: {error:?}"))
            });
            assert_eq!(together.0, on.len() as u64, "seed {seed}, list {nth}: {} keys", keys.len());
            assert!(together.1 <= alone.1, "seed {seed}, list {nth}: {} bytes, {} by gets", together.1, alone.1);
            lists += 1;
            shared += u64::from(together.0 * 4 < alone.0);
            spared += u64::from(together.1 < alone.1);
            // Two of them the other way about.
            let mut keys = keys;
            let at = drawn.below(keys.len() as u64) as usize;
            let Some(after) = (at + 1..keys.len()).find(|after| keys[*after] > keys[at]) else { continue };
            keys.swap(at, after);
            let (cost, answered) = readers[0]
                .read(|db| {
                    let (mut answered, before) = (0, (db.pages_searched(), db.store().bytes_copied()));
                    let refusal = db.get_many_with(At::Newest, TREE, &keys, &mut |_, _| answered += 1);
                    assert!(matches!(refusal, Err(tree::Error::OutOfOrder)), "{refusal:?}");
                    Ok(((db.pages_searched() - before.0, db.store().bytes_copied() - before.1), answered))
                })
                .unwrap_or_else(|error| panic!("seed {seed}, list {nth}: {error:?}"));
            assert_eq!((cost, answered), ((0, 0), 0), "seed {seed}, list {nth}: keys out of order");
            refused += 1;
        }
    }
    eprintln!("keys together: {lists} lists, {shared} sharing most of their paths, {spared} copying less, {refused}");
    assert!(lists == 120 && shared >= 40 && spared >= 20 && refused >= 80, "{shared}, {spared}, {refused}");
}
