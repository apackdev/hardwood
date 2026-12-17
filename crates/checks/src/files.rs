//! Any files, given to everything that opens a database: `file.any-bytes-safe`, for what lies behind a root.
//!
//! [`crate::bytes`] gives drawn bytes to the format's readers and to a store. A database does not read a page on the
//! page's own word: it reads it if its checksum and its stamp are what its parent says, and so up to the newest
//! checkpoint the journal records, whose record is held to a checksum and to the chain hash of the one before. So
//! files of bytes drawn at random are turned away at the first record and nothing behind it is run. [`any_files`]
//! takes the files of a database that was made, changes them where its input says, and then makes right what holds
//! them together, from the leaves up (`Sealing`): so that a recovery takes the changed files for a database's, and
//! what was changed is met by whatever reads it. A change may also be made after that, and is then damage.
//!
//! What it holds is that nothing panics, whatever the files are, in anything a database is asked: an open with the
//! journal replayed, and one that writes nothing; every read, of the newest commit and of a snapshot; every kind of
//! write, committed and rolled back; a checkpoint, giving space back, a close, and the open after it; and a recovery
//! of a session whose sync failed; and a second process on the database beside the first, each following the other. What
//! each answers is not looked at: of files that are nobody's, no answer is
//! wrong. That no allocation is one the files' size does not bound is the fuzzer's to hold, as it is there.
//!
//! **It is of a build without checks.** What a build with checks asserts of itself is true of files the kernel wrote, and
//! a page that is sealed and was not laid by it can break any of it: a page named twice, a count that is not its rows'. So
//! what is held is what a program that uses the kernel is given, and [`any_files`] refuses to be run in the other. A page
//! damaged and not sealed is refused by its checksum, and in either build.
//!
//! The lock file is drawn as it lies when nobody has the database open, which is when a file of it is found. While
//! processes have it open it is memory they share, and what one of them writes there is the kernel's own.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::sync::LazyLock;

use hardwood_format::catalog::{Field, Layout};
use hardwood_format::hash::{Blake3, crc32c};
use hardwood_format::seq::Seq;
use hardwood_format::{file, journal, page};
use hardwood_kernel::commit::{Error, Hold, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::system::File;
use hardwood_kernel::tree::{self, At, Db, Range};
use hardwood_sim::machine::{Machine, Name, Process};

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: usize = 4096;
/// How long a file may be on the machine the files are opened on: several times what any of them is.
const DISK: u64 = 8 << 20;
const ALL: Range = (Bound::Unbounded, Bound::Unbounded);
/// A tree that keeps every summary there is.
const SUMMED: Layout =
    Layout { sum: Some(Field { at: 0, width: 4 }), least_and_greatest: Some(Field { at: 4, width: 8 }) };

/// The files of a database: the data file, each segment of the journal with the zeros that end it left out, and the
/// lock file's words.
#[derive(Clone)]
struct Files {
    data: Vec<u8>,
    /// Each segment's number, its bytes up to the end of its last record, and how many it is with the zeros after it.
    segments: Vec<(u64, Vec<u8>, u64)>,
    words: Vec<u64>,
}

/// Where the last record of a segment ends. A record may end in zeros, as a checkpoint's does where none was newest
/// before it, so that is not where the zeros begin.
fn end_of_records(segment: &[u8]) -> usize {
    let mut at = journal::Segment::BYTES;
    while let Some(len) = segment.get(at..at + 4).map(|four| u32::from_le_bytes(four.try_into().expect("4"))) {
        if len < 40 {
            break;
        }
        at += len as usize;
    }
    at.min(segment.len())
}

impl Files {
    fn of(machine: &Machine) -> Files {
        let mut files = Files { data: Vec::new(), segments: Vec::new(), words: machine.shared().unwrap_or_default() };
        for name in machine.names() {
            let mut bytes = machine.bytes(name).expect("a file that has a name is there");
            match name {
                Name::Data => files.data = bytes,
                Name::Segment(number) => {
                    let len = bytes.len() as u64;
                    bytes.truncate(end_of_records(&bytes));
                    files.segments.push((number, bytes, len));
                }
                Name::Own(_) => {}
            }
        }
        files
    }

    /// A machine that has these files, and nobody on it. A file says how many of its pages have been given out, and a
    /// commit grows the file to hold what it gives out after: so the disk has a size, as any has.
    fn machine(&self) -> Machine {
        let segments = self.segments.iter().map(|(number, bytes, len)| {
            let mut bytes = bytes.clone();
            bytes.resize(bytes.len().max(*len as usize), 0);
            (Name::Segment(*number), bytes)
        });
        let words = (!self.words.is_empty()).then(|| self.words.clone());
        Machine::left_with(segments.chain([(Name::Data, self.data.clone())]), words, DISK)
    }

    /// Change the files as six bytes say: what is changed, a page or a segment, two bytes of a place in it, and two
    /// of what to put there.
    fn change(&mut self, change: [u8; 6]) {
        let [what, which, low, high, one, other] = change;
        let place = usize::from(u16::from_le_bytes([low, high]));
        let pages = self.data.len() / PAGE;
        match what & 7 {
            // A byte of a page, or two, or the eight of a number that is small or as large as there is. One place in
            // two is where a page's header and its slots are.
            how @ 0..=3 if pages > 0 => {
                let at = usize::from(which) % pages * PAGE + if high & 0x80 == 0 { place % PAGE } else { place % 96 };
                let eight = if other & 1 == 0 { u64::from(one).to_le_bytes() } else { [0xFF; 8] };
                let (two, width) = ([one, other], [1, 1, 2, 8][usize::from(how)]);
                let put: &[u8] = if width == 8 { &eight } else { &two[..width] };
                let end = (at + width).min(self.data.len());
                self.data[at..end].copy_from_slice(&put[..end - at]);
            }
            // A page where another should be.
            4 if pages > 0 => {
                let (from, to) = (usize::from(one) % pages * PAGE, usize::from(which) % pages * PAGE);
                self.data.copy_within(from..from + PAGE, to);
            }
            5 if !self.segments.is_empty() => {
                let nth = usize::from(which) % self.segments.len();
                let segment = &mut self.segments[nth].1;
                if !segment.is_empty() {
                    let at = place % segment.len();
                    segment[at] = one;
                }
            }
            6 if !self.words.is_empty() => {
                let at = place % self.words.len();
                self.words[at] = [u64::from(one), u64::from(one) << 56, u64::MAX][usize::from(other % 3)];
            }
            // The data file, or a segment, cut short or made longer.
            7 => {
                if which & 1 == 0 {
                    self.data.resize(self.data.len().saturating_add(PAGE).min(place * 4), one);
                } else if let Some((_, segment, len)) = self.segments.last_mut() {
                    segment.truncate(place);
                    *len = if other & 1 == 0 { segment.len() as u64 } else { *len };
                }
            }
            _ => {}
        }
    }
}

/// What makes changed files hold together again: each page's checksum, the checksum and the stamp its parent says of
/// it, the hash of each value and key that lies in pages of its own, the chain of the space, and each record's
/// checksum and the chain hash the one after it carries. It knows where in a page each lies by the layouts the format
/// says, and uses none of its readers: what they refuse is still to be sealed, as far as it can be followed.
///
/// What a page says of how many keys are under another, of what they hash to and of what they are summed to is left as
/// it lies, changed or not: nothing holds a page to it but a walk of the whole.
struct Sealing<'f> {
    data: &'f mut [u8],
    /// The pages sealed, each with its checksum and its stamp.
    sealed: BTreeMap<u64, [u8; 12]>,
    /// The pages being sealed: one that leads back to itself is left as it is.
    within: BTreeSet<u64>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?)))
}

fn u48_at(bytes: &[u8], at: usize) -> Option<u64> {
    let six = bytes.get(at..at + 6)?;
    Some(six.iter().rev().fold(0, |number, byte| number << 8 | u64::from(*byte)))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

impl Sealing<'_> {
    /// Where in the file `pages` pages from `number` lie, if they are in it.
    fn place(&self, number: u64, pages: u64) -> Option<std::ops::Range<usize>> {
        let at = usize::try_from(number.checked_mul(PAGE as u64)?).ok()?;
        let end = at.checked_add(usize::try_from(pages.checked_mul(PAGE as u64)?).ok()?)?;
        (number > 0 && end <= self.data.len()).then_some(at..end)
    }

    /// What says where bytes lie in pages of their own, at `at` of the file (`format::leaf::Spill`: how many, the first
    /// page, and their hash): the hash made that of the bytes there. With a head, it is the head that says where they
    /// lie, and it is sealed too.
    fn spill(&mut self, at: usize, head: bool) -> Option<()> {
        let (len, page) = (u64_at(self.data, at)?, u48_at(self.data, at + 8)?);
        let take = usize::try_from(len).ok()?;
        let hash = if head {
            let place = self.place(page, 1)?;
            let runs = u16_at(&self.data[place.clone()], 2)?;
            let mut hash = Blake3::new();
            let mut left = take;
            for nth in 0..runs.min(PAGE / 12) {
                let run = place.start + 40 + 12 * nth;
                let lies = self.place(u48_at(self.data, run)?, u48_at(self.data, run + 6)?)?;
                let bytes = &self.data[lies];
                hash.update(&bytes[..bytes.len().min(left)]);
                left -= bytes.len().min(left);
            }
            let hash = hash.finish_128();
            self.data[place.start + 24..place.start + 40].copy_from_slice(&hash);
            let _ = page::seal(&mut self.data[place]);
            hash
        } else {
            let lies = self.place(page, len.div_ceil(PAGE as u64))?;
            Blake3::of(&self.data[lies][..take])
        };
        self.data.get_mut(at + 14..at + 30)?.copy_from_slice(&hash);
        Some(())
    }

    /// Seal a page of a tree and everything it leads to, and say its checksum and its stamp. `catalog` is whether its
    /// leaves' values are the catalog's entries, each of which leads to a tree's root.
    fn node(&mut self, number: u64, catalog: bool) -> Option<[u8; 12]> {
        if let Some(sealed) = self.sealed.get(&number) {
            return Some(*sealed);
        }
        let place = self.place(number, 1)?;
        if !self.within.insert(number) {
            return None;
        }
        let entries = u16_at(self.data, place.start + 2)?.min(PAGE / 2);
        for nth in 0..entries {
            // One that cannot be followed is left as it lies.
            let _ = match self.data[place.start] {
                1 => self.cell(place.start, nth, catalog),
                2 => self.entry(place.start, nth, catalog),
                _ => None,
            };
        }
        self.within.remove(&number);
        let _ = page::seal(&mut self.data[place.clone()]);
        let mut sealed = [0; 12];
        sealed.copy_from_slice(&self.data[place.start + 4..place.start + 16]);
        self.sealed.insert(number, sealed);
        Some(sealed)
    }

    fn cell(&mut self, page: usize, nth: usize, catalog: bool) -> Option<()> {
        let prefix = u16_at(self.data, page + 16)?;
        let at = page + u16_at(self.data, page + 18 + prefix + 2 * nth)?;
        let flags = *self.data.get(at)?;
        let (key, value) = (u16_at(self.data, at + 1)?, u16_at(self.data, at + 3)?);
        let mut at = at + 5 + key;
        if flags & 1 != 0 {
            let _ = self.spill(at, false);
            at += 30;
        }
        if flags & 2 != 0 {
            self.spill(at, flags & 4 != 0)?;
        } else if catalog && value >= 18 {
            let sealed = self.node(u48_at(self.data, at)?, false)?;
            self.data.get_mut(at + 6..at + 18)?.copy_from_slice(&sealed);
        }
        Some(())
    }

    fn entry(&mut self, page: usize, nth: usize, catalog: bool) -> Option<()> {
        let prefix = u16_at(self.data, page + 16)?;
        let at = page + u16_at(self.data, page + 20 + prefix + 2 * nth)?;
        let flags = *self.data.get(at)?;
        let mut at = at + 3 + u16_at(self.data, at + 1)?;
        if flags & 1 != 0 {
            let _ = self.spill(at, false);
            at += 30;
        }
        let sealed = self.node(u48_at(self.data, at)?, catalog)?;
        self.data.get_mut(at + 6..at + 18)?.copy_from_slice(&sealed);
        Some(())
    }

    /// Seal a page of the space and those before it in its chain, and say its checksum and its stamp.
    fn space(&mut self, number: u64) -> Option<[u8; 12]> {
        if let Some(sealed) = self.sealed.get(&number) {
            return Some(*sealed);
        }
        let place = self.place(number, 1)?;
        if !self.within.insert(number) {
            return None;
        }
        let before = u48_at(self.data, place.start + 16)?;
        if let Some(sealed) = self.space(before) {
            self.data[place.start + 22..place.start + 34].copy_from_slice(&sealed);
        }
        self.within.remove(&number);
        let _ = page::seal(&mut self.data[place.clone()]);
        let mut sealed = [0; 12];
        sealed.copy_from_slice(&self.data[place.start + 4..place.start + 16]);
        self.sealed.insert(number, sealed);
        Some(sealed)
    }

    /// Seal a checkpoint's record from where what it carries begins: what it says of its root and of its space.
    fn checkpoint(&mut self, carries: &mut [u8]) -> Option<()> {
        if *carries.get(24)? == 1 {
            let sealed = self.node(u48_at(carries, 25)?, true);
            if let Some(sealed) = sealed {
                carries.get_mut(31..43)?.copy_from_slice(&sealed);
            }
        }
        // As a value in pages of its own is named, at 76: how many bytes the chain is, its newest page, and that
        // page's hash.
        let newest = u48_at(carries, 84)?;
        self.space(newest)?;
        let place = self.place(newest, 1)?;
        let hash = Blake3::of(&self.data[place]);
        carries.get_mut(90..106)?.copy_from_slice(&hash);
        Some(())
    }
}

impl Files {
    /// Make what holds the files together right again, the journal's checkpoints naming the trees that are sealed.
    fn seal(&mut self) {
        let mut sealing = Sealing { data: &mut self.data, sealed: BTreeMap::new(), within: BTreeSet::new() };
        let mut follows: Option<[u8; 16]> = None;
        for (_, segment, _) in &mut self.segments {
            if segment.len() < journal::Segment::BYTES {
                continue;
            }
            let sum = crc32c(0, &segment[..40]);
            segment[40..44].copy_from_slice(&sum.to_le_bytes());
            let mut at = journal::Segment::BYTES;
            while let Some(len) = segment.get(at..at + 4).map(|four| u32::from_le_bytes(four.try_into().expect("4"))) {
                // A record is at least its header, and one that says it goes past what the file has is its last.
                let Some(record) = segment.get_mut(at..at + len as usize).filter(|record| record.len() >= 40) else {
                    break;
                };
                if let Some(follows) = follows {
                    record[24..40].copy_from_slice(&follows);
                }
                if record[8] == 3 {
                    let _ = sealing.checkpoint(&mut record[40..]);
                }
                let sum = crc32c(crc32c(crc32c(0, &record[..4]), &[0; 4]), &record[8..]);
                record[4..8].copy_from_slice(&sum.to_le_bytes());
                follows = Some(journal::chain(record));
                at += len as usize;
            }
        }
    }
}

fn key(n: u32) -> Vec<u8> {
    format!("k{n:05}").into_bytes()
}

/// A value of `len` bytes with a field in its first four and another in the eight after.
fn value(n: u32, len: usize) -> Vec<u8> {
    let mut value = vec![n as u8; len.max(12)];
    value[..4].copy_from_slice(&n.to_be_bytes());
    value[4..12].copy_from_slice(&u64::from(n).wrapping_mul(0x9E37_79B9).to_be_bytes());
    value
}

/// A tree of every shape of row: short ones, a key that goes on elsewhere, a value in pages of its own and one that has
/// been appended to.
fn every_row(db: &mut Db<hardwood_sim::machine::Descriptor>, tree: &[u8], rows: u32) -> Result<(), tree::Error> {
    for n in 0..rows {
        db.put(tree, &key(n), &value(n, 40 + n as usize % 50))?;
    }
    for n in 0..2 {
        db.put(tree, &[&key(n)[..], &[b'l'; 700]].concat(), &value(n, 20))?;
        db.put(tree, &[b'v', n as u8], &value(n, 1_100 + 3_200 * n as usize))?;
    }
    db.append(tree, b"grown", &[7; 4_500]).map(|_| ())
}

/// The databases whose files are changed. One whose newest checkpoint is all there is to replay; one with every kind of
/// operation after it, and its process gone without a word; a small one of few pages, where a change drawn at random
/// lands in something; and one as small with nothing to replay. A commit replayed is held to the hash of what there is as
/// of it, so a changed row under one that a replay changes is refused there, and what comes after an open is run over such
/// rows only where nothing is replayed.
static MADE: LazyLock<[Files; 4]> = LazyLock::new(|| {
    let made = |rows: u32, tail: bool| {
        let machine = Machine::new();
        let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
        let first = hold.transact(|db| {
            db.create_tree(b"summed", SUMMED)?;
            every_row(db, b"summed", rows)?;
            every_row(db, b"t", rows / 4)?;
            db.put(b"u", b"one", b"row")
        });
        let seq = first.expect("it is committed").0;
        hold.checkpoint().expect("it is taken");
        let more = hold.transact(|db| {
            db.append(b"t", b"grown", &[8; 4_000])?;
            db.delete_range(b"summed", &(Bound::Included(key(rows / 3)), Bound::Excluded(key(rows / 2))))?;
            db.drop_tree(b"u")?;
            db.advance(b"feed", None, seq)
        });
        more.expect("it is committed");
        hold.transact(|db| every_row(db, b"dropped", rows / 2)).expect("it is committed");
        hold.transact(|db| db.drop_tree(b"dropped")).expect("it is committed");
        hold.checkpoint().expect("it is taken");
        if tail {
            written_every_way(&mut hold, b"t", b"summed");
        } else {
            hold.close(true);
        }
        Files::of(&machine)
    };
    [made(400, false), made(400, true), made(8, true), made(8, false)]
});

/// Keep going where something is refused: of files that are nobody's, a refusal is an answer.
fn goes_on<T, E>(answer: Result<T, E>) -> Option<T> {
    answer.ok()
}

/// Every read there is, of every tree there is, at `at`.
fn read_every_way<F: File>(db: &mut Db<F>, at: At) {
    let mut names = goes_on(db.trees(at)).unwrap_or_default();
    names.truncate(8);
    names.extend([b"t".to_vec(), b"no such tree".to_vec()]);
    goes_on(db.content(at));
    goes_on(db.ends(at));
    goes_on(db.cursors(at));
    let seqs = [Seq::NONE, Seq::new(1, 1), Seq::new(1, 3), Seq::new(u32::MAX, u32::MAX)];
    for seq in seqs {
        goes_on(db.names_changed_since(at, &ALL, seq));
    }
    for name in &names {
        goes_on(db.made(at, name));
        goes_on(db.content_hash(at, name));
        // The keys as the tree gives them, from either end, and some it does not have.
        let rows = |db: &mut Db<F>, backward| goes_on(db.scan(at, name, &ALL, backward, 300)).unwrap_or_default();
        let mut keys: Vec<Vec<u8>> = rows(db, false).into_iter().step_by(29).map(|(key, _)| key.to_vec()).collect();
        keys.extend(rows(db, true).into_iter().step_by(61).map(|(key, _)| key.to_vec()));
        keys.extend([Vec::new(), key(3), key(150), [&key(0)[..], &[b'l'; 700]].concat(), b"grown".to_vec()]);
        keys.push(vec![0xFF; 3]);
        let middle = (Bound::Excluded(key(2)), Bound::Included(key(190)));
        let from_a_key = (Bound::Included(keys[0].clone()), Bound::Unbounded);
        for range in [&ALL, &middle, &from_a_key] {
            goes_on(db.count(at, name, range));
            goes_on(db.sum(at, name, range));
            goes_on(db.least_and_greatest(at, name, range));
            for seq in seqs {
                goes_on(db.changed_since(at, name, range, seq));
            }
            goes_on(db.scan_with(at, name, range, true, &mut |key, value| key.len() + value.len() < 5_000));
        }
        for key in &keys {
            goes_on(db.get(at, name, key));
            goes_on(db.rank(at, name, key));
        }
        keys.sort();
        goes_on(db.get_many_with(at, name, &keys, &mut |_, _| {}));
        for n in [0, 1, 77, u64::MAX] {
            goes_on(db.select(at, name, n));
        }
    }
}

/// Every kind of write, each in a commit of its own, to the trees `one` and `other`.
fn written_every_way(hold: &mut Hold<Process>, one: &[u8], other: &[u8]) {
    goes_on(hold.transact(|db| db.put(one, &key(5), &value(5, 30))));
    goes_on(hold.transact(|db| {
        for n in (0..400).step_by(90) {
            db.put(other, &key(n), &value(n + 1, 60))?;
            db.delete(other, &key(n + 1))?;
        }
        Ok(())
    }));
    goes_on(hold.transact(|db| every_row(db, one, 30)));
    goes_on(hold.transact(|db| {
        db.append(one, b"grown", &[9; 300])?;
        db.append(one, &[b'v', 0], b"more")?;
        db.append(one, &key(7), b"a little")
    }));
    goes_on(hold.transact(|db| {
        // What a mark takes back, and what it lets stand.
        let mark = db.savepoint()?;
        db.delete_range(one, &(Bound::Excluded(key(10)), Bound::Included(key(300))))?;
        read_every_way(db, At::Writing);
        db.rollback(mark)?;
        let mark = db.savepoint()?;
        db.delete_range(other, &(Bound::Included(key(200)), Bound::Unbounded))?;
        db.release(mark)
    }));
    goes_on(hold.transact(|db| {
        // Where what is there is what is expected, and where it is not.
        let was = db.get(At::Writing, one, &key(8))?;
        db.compare_and_put(one, &key(8), was.as_deref(), Some(&value(8, 50)))?;
        db.compare_and_put(one, &key(9), Some(b"another"), None)?;
        db.insert_if_absent(one, &key(8), &value(9, 40))?;
        db.insert_if_absent(one, b"not there", &value(9, 40))
    }));
    goes_on(hold.transact(|db| {
        let cursors = db.cursors(At::Writing)?;
        let Some((name, seq)) = cursors.into_iter().next() else { return Ok(()) };
        db.advance(&name, Some(seq), Seq::new(seq.epoch(), seq.place() + 1))?;
        db.end_cursor(&name, Seq::new(seq.epoch(), seq.place() + 1))
    }));
    goes_on(hold.transact(|db| db.delete_range(one, &(Bound::Unbounded, Bound::Excluded(key(30))))));
    goes_on(hold.transact(|db| db.swap(one, other)));
    goes_on(hold.transact(|db| {
        db.create_tree(b"made", SUMMED)?;
        db.put(b"made", b"k", &value(1, 20))?;
        db.rename(b"made", b"named again")?;
        db.maintains()
    }));
    // A value staged and then linked, and a tree built aside and then planted.
    if let Some(lease) = goes_on(hold.lease(3)) {
        goes_on(hold.fill(&lease, 0, &[3; 4_200]));
        if let Some(sealed) = goes_on(hold.sealed(&lease, 4_200)) {
            goes_on(hold.transact(|db| db.link(one, b"linked", sealed)));
        }
        goes_on(hold.end_lease(lease));
    }
    if let Some(mut loading) =
        (hold.lock_file().committed() != Seq::NONE).then(|| goes_on(hold.begin_load(Layout::default()))).flatten()
    {
        for n in 0..90 {
            goes_on(hold.load(&mut loading, &key(n), &value(n, 100)));
        }
        if let Some(Some(planted)) = goes_on(hold.loaded(&mut loading)) {
            goes_on(hold.transact(|db| db.plant(b"planted", &planted)));
        }
        for lease in loading.into_leases() {
            goes_on(hold.end_lease(lease));
        }
    }
    goes_on(hold.transact(|db| db.drop_tree(other)));
}

/// Open the database `database` on `machine`, if it opens, and ask everything of it.
fn opened(machine: &Machine, database: file::Database) {
    if let Some(mut unlocked) = goes_on(Unlocked::open(machine.process(), database, LEAST)) {
        goes_on(unlocked.read(|db| {
            read_every_way(db, At::Writing);
            Ok(())
        }));
    }
    let Some(mut hold) = goes_on(Hold::open(machine.process(), database, LEAST)) else { return };
    let read = |hold: &mut Hold<Process>| {
        if let Some(mut reader) = goes_on(hold.read()) {
            goes_on(reader.read(|db| {
                db.track();
                read_every_way(db, At::Newest);
                db.tracked();
                Ok(())
            }));
        }
        if let Some(mut reader) = goes_on(hold.read_kept()) {
            goes_on(reader.read(|db| db.content(At::Newest)));
        }
        goes_on(hold.changes(Seq::NONE));
        goes_on(hold.changes(Seq::new(1, 2)));
    };
    read(&mut hold);
    written_every_way(&mut hold, b"t", b"summed");
    // Another process on it, which follows what this one did, and is followed.
    if let Some(mut other) = goes_on(Hold::open(machine.process(), database, LEAST)) {
        goes_on(other.transact(|db| db.put(b"t", b"of another", b"process")));
        goes_on(hold.transact(|db| db.put(b"t", b"of this one", b"after it")));
        read(&mut other);
        goes_on(other.transact(|db| every_row(db, b"summed", 20)));
        goes_on(other.checkpoint());
        goes_on(hold.catch_up());
        read(&mut hold);
        other.close(true);
    }
    goes_on(hold.sync());
    goes_on(hold.checkpoint());
    goes_on(hold.give_back(1));
    written_every_way(&mut hold, b"summed", b"t");
    goes_on(hold.transact(|db| db.verify(Seq::NONE)));
    // A sync that fails, and the recovery of the session with this process still there: the pages written again.
    machine.refuse_next_sync(Name::Data);
    let failed: Result<_, Error> = hold.checkpoint();
    if failed.is_err() {
        goes_on(hold.recover());
        goes_on(hold.transact(|db| db.put(b"t", b"after", b"the recovery")));
    }
    hold.close(true);
    drop(hold);
    if let Some(mut hold) = goes_on(Hold::open(machine.process(), database, LEAST)) {
        goes_on(hold.transact(|db| db.verify(Seq::NONE)));
        hold.close(false);
    }
}

/// Give `data` to everything that opens a database. Its first byte says which database's files are changed and whether
/// they are sealed after; each six after that are a change, made before the sealing or after it.
///
/// # Panics
///
/// If something that opens, reads or writes a database does what the module says it never does, and in a build with
/// checks, of which it is not held.
pub fn any_files(data: &[u8]) {
    let with_checks = cfg!(debug_assertions);
    assert!(!with_checks, "what a build with checks asserts is of files the kernel wrote: run it in release");
    let Some((how, changes)) = data.split_first() else { return };
    let mut files = MADE[usize::from(how & 3) % MADE.len()].clone();
    let changes = || changes.as_chunks::<6>().0.iter().take(64);
    for change in changes().filter(|change| change[0] & 8 == 0) {
        files.change(*change);
    }
    if how & 4 == 0 {
        files.seal();
    }
    for change in changes().filter(|change| change[0] & 8 != 0) {
        files.change(*change);
    }
    // Which database it is is what its file says, as an open by its path has it.
    let database = file::Header::from_bytes(&files.data).map_or(WHICH, |header| header.database());
    opened(&files.machine(), database);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sealing changes nothing of files that were not changed: it has every place right, and what it makes is what
    /// the kernel writes. And the files as they were made open, and hold what was put there.
    #[test]
    fn what_was_not_changed_is_sealed_already() {
        for files in MADE.iter() {
            let mut sealed = files.clone();
            sealed.seal();
            assert!(sealed.data == files.data, "the data file is as it was");
            assert!(sealed.segments == files.segments, "and so is the journal");
            let hold = Hold::open(files.machine().process(), WHICH, LEAST);
            let mut hold = hold.expect("it opens");
            hold.transact(|db| db.verify(Seq::NONE)).expect("every page is what its parent says");
            let (_, trees) = hold.transact(|db| db.trees(At::Newest)).expect("it is read");
            assert!(trees.len() >= 3, "{trees:?}");
        }
    }

    /// The checkpoint a recovery of the files stands on, if it stands on one.
    fn stands_on(files: &Files) -> Option<Seq> {
        match Unlocked::open(files.machine().process(), WHICH, LEAST) {
            Ok(unlocked) => Some(unlocked.on()),
            // Refused past it, for what a commit after it comes to over the changed page.
            Err(Error::Replayed { .. }) => Some(Seq::new(1, 5)),
            Err(_) => None,
        }
    }

    /// A changed page is believed once it is sealed, and is not where it is not: else what the drawn files hold is of
    /// nothing but checksums. Each leaf the newest checkpoint reaches, its last byte changed, which is of its first row's
    /// value: a recovery stands on that checkpoint with the files sealed, and without goes back to the one before.
    #[test]
    fn a_changed_page_is_believed_where_it_is_sealed_and_only_there() {
        for files in MADE.iter() {
            let newest = stands_on(files).expect("it opens");
            assert_eq!(newest, Seq::new(1, 5), "it is of the last commit before it was taken");
            let (mut reached, mut believed) = (0, 0);
            for page in 1..files.data.len() / PAGE {
                let mut changed = files.clone();
                changed.data[page * PAGE + PAGE - 1] ^= 1;
                if changed.data[page * PAGE] != 1 || stands_on(&changed) == Some(newest) {
                    continue;
                }
                reached += 1;
                changed.seal();
                believed += usize::from(stands_on(&changed) == Some(newest));
            }
            // One is the catalog's, whose last byte is of a root's entry, and that is no entry once it is changed.
            assert!(
                reached >= 4 && believed + 1 >= reached,
                "{believed} of the {reached} leaves it reads were believed"
            );
        }
    }

    /// A page named by every entry of the branch over it, and that by every entry of the one over it, and so on: the
    /// names a catalog has are then as many as the paths to them, which no file's length bounds. The list of them is
    /// refused where a name does not come after the one before, and a recovery, which lists them, stands on no such
    /// checkpoint.
    // holds: file.a-walk-ends
    #[test]
    fn a_catalog_whose_pages_are_named_over_and_over_lists_no_more_names_than_it_has() {
        use hardwood_format::leaf;
        let files = &MADE[0];
        // What the newest checkpoint's record carries.
        let (nth, at) = {
            let mut newest = None;
            for (nth, (_, segment, _)) in files.segments.iter().enumerate() {
                let mut at = journal::Segment::BYTES;
                while let Some(len) =
                    segment.get(at..at + 4).map(|four| u32::from_le_bytes(four.try_into().expect("4")))
                {
                    if segment[at + 8] == 3 {
                        newest = Some((nth, at + 40));
                    }
                    at += len as usize;
                }
            }
            newest.expect("it has a checkpoint")
        };
        let root = u48_at(&files.segments[nth].1, at + 25).expect("it has a catalog");
        let stamp = page::Header::read(&files.data[root as usize * PAGE..][..PAGE]).expect("a page").stamp;
        // Leaves an open reads nothing of, written over: nothing here reads the trees they may be of.
        let unread = |page: &u64| {
            let mut changed = files.clone();
            changed.data[*page as usize * PAGE + PAGE - 1] ^= 1;
            files.data[*page as usize * PAGE] == 1 && stands_on(&changed) == Some(Seq::new(1, 5))
        };
        let over: Vec<u64> = (2..(files.data.len() / PAGE) as u64).filter(unread).take(4).collect();
        assert_eq!(over.len(), 4);
        // Over the catalog as it was, whose names named again are out of order. And over a leaf of no rows, where nothing
        // is out of order and nothing is found, and what ends the walk is how many pages the file has.
        for (wide, empty) in [(1, false), (60, false), (60, true)] {
            let (mut files, mut root, mut over) = (files.clone(), root, &over[..]);
            if empty {
                (root, over) = (over[0], &over[1..]);
                let page = &mut files.data[root as usize * PAGE..][..PAGE];
                page.fill(0);
                leaf::Writer::new(page, stamp, &[]).expect("a page holds it").finish();
            }
            let files = over_and_over(files, (nth, at), (root, stamp), over, wide);
            let opened = Unlocked::open(files.machine().process(), WHICH, LEAST);
            match opened {
                Ok(mut unlocked) if wide == 1 => {
                    let names = unlocked.read(|db| db.trees(At::Writing)).expect("the catalog is as it was");
                    assert!(names.len() >= 3, "{names:?}");
                }
                opened => {
                    assert_eq!(opened.map(|_| wide).err(), Some(Error::NoCheckpoint), "{wide} entries, empty: {empty}")
                }
            }
        }
    }

    /// The files with the pages `over` written over as branches of `wide` entries, all of the first leading to `root`, of
    /// the next to the first, and the last named the catalog's root by what the checkpoint's record at `carries` says.
    fn over_and_over(
        mut files: Files,
        (nth, at): (usize, usize),
        (root, stamp): (u64, Seq),
        over: &[u64],
        wide: u16,
    ) -> Files {
        use hardwood_format::PageNumber;
        use hardwood_format::branch::{self, Child};
        use hardwood_format::leaf::Part;
        let mut below = root;
        for &number in over {
            let mut page = vec![0; PAGE];
            let mut writer = branch::Writer::new(&mut page, stamp, &[], 0).expect("a page holds it");
            for n in 0..wide {
                let page = PageNumber::new(below).expect("a page");
                let child = Child { page, checksum: 0, stamp, interval: stamp, count: 1, hash: [0; 16] };
                let key = n.to_be_bytes();
                writer.push(&branch::Entry { key: Part::whole(&key), child, summary: &[] }).expect("there is room");
            }
            writer.finish();
            files.data[number as usize * PAGE..][..PAGE].copy_from_slice(&page);
            below = number;
        }
        let carries = &mut files.segments[nth].1[at..];
        carries[25..31].copy_from_slice(&below.to_le_bytes()[..6]);
        carries[75] += over.len() as u8;
        files.words = Vec::new();
        files.seal();
        files
    }
}
