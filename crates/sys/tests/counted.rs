//! What a commit asks of the real system, counted: a system that hands every call to a [`Directory`] and counts the
//! writes, the bytes, the syncs, the grows, the cuts and the holes punched, and how many times a file was asked its
//! length ([`Handle::asked`]). The figures were written before the run that first read them.

#![cfg(any(unix, windows))]

use std::alloc::{GlobalAlloc, Layout, System as Heap};
use std::cell::Cell;
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use hardwood_kernel::commit::{Hold, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::space::Space;
use hardwood_kernel::system::{Fault, File, How, Lock, System};
use hardwood_kernel::tree::At;
use hardwood_sys::{Directory, Handle};

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;
const ROWS: u32 = 2_000;

/// What a grow of the data file adds to a commit's asks of a length: none, the grow being handed the length the store
/// knows (W9, W11). A build with checks asks once, to hold what it was handed equal to the length.
const GROW_ASKS: u64 = if cfg!(debug_assertions) { 1 } else { 0 };

/// What a commit asks of a length where it grows nothing, by a process that took the writer lock last: none, the data
/// file as long as it knows (W11). A build with checks asks the data file as the write opens, to hold to it the length
/// it knows, and the journal's segment, to hold to it the length the journal keeps (W10).
const COMMIT_ASKS: u64 = if cfg!(debug_assertions) { 2 } else { 0 };

/// What a commit asks more where another process has taken the writer lock since this one let it go: the data file's
/// length, measured as its write opens (W11). A build with checks asks it there anyway.
const MOVED_ASKS: u64 = if cfg!(debug_assertions) { 0 } else { 1 };

/// The allocator, counting what this thread asks of it: each test is a thread of its own.
struct Asked;

thread_local! {
    static ASKS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static ROOMS: Cell<u64> = const { Cell::new(0) };
    static MOST: Cell<u64> = const { Cell::new(0) };
    static ROOMS_HELD: Cell<i64> = const { Cell::new(0) };
}

/// Whether an ask is for a page's room: a page's bytes, and no more beside them than a count of who holds them.
fn is_a_page_s(size: usize) -> bool {
    (PAGE as usize..=PAGE as usize + 32).contains(&size)
}

/// Count a room of a page as held, or one held as given back: `by` of `size` bytes, if that is a page's room.
fn holds(size: usize, by: i64) {
    if is_a_page_s(size) {
        let _ = ROOMS_HELD.try_with(|held| held.set(held.get() + by));
    }
}

// SAFETY: every call is the system allocator's, with what it was given; the count is a thread's own cell, which
// asks the allocator nothing.
unsafe impl GlobalAlloc for Asked {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKS.try_with(|asks| asks.set((asks.get().0 + 1, asks.get().1 + layout.size() as u64)));
        let _ = MOST.try_with(|most| most.set(most.get().max(layout.size() as u64)));
        if is_a_page_s(layout.size()) {
            let _ = ROOMS.try_with(|rooms| rooms.set(rooms.get() + 1));
        }
        holds(layout.size(), 1);
        // SAFETY: the caller's layout, as it gave it.
        unsafe { Heap.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        holds(layout.size(), -1);
        // SAFETY: what `alloc` gave for this layout.
        unsafe { Heap.dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = ASKS.try_with(|asks| asks.set((asks.get().0 + 1, asks.get().1 + size as u64)));
        let _ = MOST.try_with(|most| most.set(most.get().max(size as u64)));
        if is_a_page_s(size) {
            let _ = ROOMS.try_with(|rooms| rooms.set(rooms.get() + 1));
        }
        holds(layout.size(), -1);
        holds(size, 1);
        // SAFETY: what `alloc` gave for this layout, and the caller's new size.
        unsafe { Heap.realloc(at, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Asked = Asked;

/// How many times this thread has asked the allocator, and for how many bytes.
fn asks() -> (u64, u64) {
    ASKS.with(Cell::get)
}

/// The most bytes this thread has asked the allocator for at once since it last asked this, which forgets it.
fn most_asked_at_once() -> u64 {
    MOST.with(|most| most.replace(0))
}

/// Whether the real system's file writes parts from where they lie, by a call of its own (W43). Where it does not,
/// a run of pages is joined in room asked for, and a count of bytes asked for is that much more.
const WRITES_PARTS: bool = cfg!(unix);

/// `bytes` where the file writes parts by a call of its own, and up to `more` over it where a run is joined.
fn or_gathered(bytes: std::ops::RangeInclusive<u64>, more: u64) -> std::ops::RangeInclusive<u64> {
    if WRITES_PARTS { bytes } else { *bytes.start()..=*bytes.end() + more }
}

/// How many times this thread has asked the allocator for a page's room.
fn rooms() -> u64 {
    ROOMS.with(Cell::get)
}

/// How many rooms of a page's size this thread has asked for and not given back.
fn rooms_held() -> i64 {
    ROOMS_HELD.with(Cell::get)
}

/// What has been asked of the system, by every file of one [`Counted`].
#[derive(Debug, Default)]
struct Counts {
    asked: AtomicU64,
    copying: AtomicU64,
    listings: AtomicU64,
    copies: AtomicU64,
    copied: AtomicU64,
    of_data: AtomicU64,
    sums: AtomicU64,
    summed: AtomicU64,
    writes: AtomicU64,
    bytes: AtomicU64,
    to_data: AtomicU64,
    syncs: AtomicU64,
    grows: AtomicU64,
    cuts: AtomicU64,
    punches: AtomicU64,
}

/// The counts as they stand: asks of the length, those of them a copy made, copies out of a file, their bytes and
/// how many were of the data file, writes, bytes written, syncs, grows, cuts, holes punched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Read {
    asked: u64,
    /// Of the asks, those a copy out of a file made.
    copying: u64,
    copies: u64,
    copied: u64,
    of_data: u64,
    /// Checksums taken, and the bytes they were taken of.
    sums: u64,
    summed: u64,
    writes: u64,
    bytes: u64,
    /// Of the bytes written, those to the data file: the rest are the journal's.
    to_data: u64,
    syncs: u64,
    grows: u64,
    cuts: u64,
    punches: u64,
}

impl Counts {
    fn read(&self) -> Read {
        Read {
            asked: self.asked.load(Relaxed),
            copying: self.copying.load(Relaxed),
            copies: self.copies.load(Relaxed),
            copied: self.copied.load(Relaxed),
            of_data: self.of_data.load(Relaxed),
            writes: self.writes.load(Relaxed),
            sums: self.sums.load(Relaxed),
            summed: self.summed.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            to_data: self.to_data.load(Relaxed),
            syncs: self.syncs.load(Relaxed),
            grows: self.grows.load(Relaxed),
            cuts: self.cuts.load(Relaxed),
            punches: self.punches.load(Relaxed),
        }
    }
}

impl Read {
    fn since(self, before: Read) -> Read {
        Read {
            asked: self.asked - before.asked,
            copying: self.copying - before.copying,
            copies: self.copies - before.copies,
            copied: self.copied - before.copied,
            of_data: self.of_data - before.of_data,
            writes: self.writes - before.writes,
            sums: self.sums - before.sums,
            summed: self.summed - before.summed,
            bytes: self.bytes - before.bytes,
            to_data: self.to_data - before.to_data,
            syncs: self.syncs - before.syncs,
            grows: self.grows - before.grows,
            cuts: self.cuts - before.cuts,
            punches: self.punches - before.punches,
        }
    }
}

/// A file of a [`Counted`]: every call is its handle's, and what the handle asked the system in it is added up.
#[derive(Debug)]
struct Tallied {
    handle: Handle,
    /// Whether it is the data file, and not a segment of the journal.
    data: bool,
    counts: Arc<Counts>,
}

impl Tallied {
    /// Do `call` on the handle, and add the asks of the length it made.
    fn asking<T>(&self, call: impl FnOnce(&Handle) -> T) -> T {
        let before = self.handle.asked();
        let answer = call(&self.handle);
        self.counts.asked.fetch_add(self.handle.asked() - before, Relaxed);
        answer
    }

    /// Do `call`, which reads the file, and add the asks it made to those of a copy as well.
    fn copying<T>(&self, call: impl FnOnce(&Handle) -> T) -> T {
        let before = self.handle.asked();
        let answer = self.asking(call);
        self.counts.copying.fetch_add(self.handle.asked() - before, Relaxed);
        answer
    }

    fn asking_mut<T>(&mut self, call: impl FnOnce(&mut Handle) -> T) -> T {
        let before = self.handle.asked();
        let answer = call(&mut self.handle);
        self.counts.asked.fetch_add(self.handle.asked() - before, Relaxed);
        answer
    }
}

impl File for Tallied {
    fn len(&self) -> u64 {
        self.asking(File::len)
    }

    fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
        self.counts.copies.fetch_add(1, Relaxed);
        self.counts.copied.fetch_add(into.len() as u64, Relaxed);
        self.counts.of_data.fetch_add(u64::from(self.data), Relaxed);
        self.copying(|handle| handle.copy_out(at, into))
    }

    fn compare(&self, at: u64, len: usize, with: &[u8]) -> Result<Ordering, Fault> {
        self.counts.copies.fetch_add(1, Relaxed);
        self.copying(|handle| handle.compare(at, len, with))
    }

    fn crc32c(&self, before: u32, input: &[u8]) -> u32 {
        self.counts.sums.fetch_add(1, Relaxed);
        self.counts.summed.fetch_add(input.len() as u64, Relaxed);
        self.handle.crc32c(before, input)
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Fault> {
        self.counts.writes.fetch_add(1, Relaxed);
        self.counts.bytes.fetch_add(bytes.len() as u64, Relaxed);
        if self.data {
            self.counts.to_data.fetch_add(bytes.len() as u64, Relaxed);
        }
        self.asking_mut(|handle| handle.write(at, bytes))
    }

    fn write_parts(&mut self, at: u64, parts: &[&[u8]]) -> Result<(), Fault> {
        let bytes = parts.iter().map(|part| part.len() as u64).sum::<u64>();
        self.counts.writes.fetch_add(1, Relaxed);
        self.counts.bytes.fetch_add(bytes, Relaxed);
        if self.data {
            self.counts.to_data.fetch_add(bytes, Relaxed);
        }
        self.asking_mut(|handle| handle.write_parts(at, parts))
    }

    fn grow(&mut self, len: u64) -> Result<(), Fault> {
        self.counts.grows.fetch_add(1, Relaxed);
        self.asking_mut(|handle| handle.grow(len))
    }

    fn grow_from(&mut self, was: u64, len: u64) -> Result<(), Fault> {
        self.counts.grows.fetch_add(1, Relaxed);
        self.asking_mut(|handle| handle.grow_from(was, len))
    }

    fn punch(&mut self, at: u64, len: u64) -> Result<(), Fault> {
        self.counts.punches.fetch_add(1, Relaxed);
        self.asking_mut(|handle| handle.punch(at, len))
    }

    fn cut(&mut self, len: u64) -> Result<(), Fault> {
        self.counts.cuts.fetch_add(1, Relaxed);
        self.asking_mut(|handle| handle.cut(len))
    }

    fn sync(&mut self) -> Result<(), Fault> {
        self.counts.syncs.fetch_add(1, Relaxed);
        self.asking_mut(File::sync)
    }

    fn syncs(&self) -> bool {
        self.handle.syncs()
    }
}

/// A directory whose files count what is asked of them.
#[derive(Debug)]
struct Counted {
    directory: Directory,
    counts: Arc<Counts>,
}

impl Counted {
    fn tallied(&self, handle: Handle, data: bool) -> Tallied {
        Tallied { handle, data, counts: Arc::clone(&self.counts) }
    }
}

impl System for Counted {
    type File = Tallied;
    type Shared = <Directory as System>::Shared;

    fn data(&mut self) -> Result<Tallied, Fault> {
        self.directory.data().map(|handle| self.tallied(handle, true))
    }

    fn segments(&self) -> Result<Vec<u64>, Fault> {
        self.counts.listings.fetch_add(1, Relaxed);
        self.directory.segments()
    }

    fn segment(&mut self, number: u64, make: bool) -> Result<Option<Tallied>, Fault> {
        Ok(self.directory.segment(number, make)?.map(|handle| self.tallied(handle, false)))
    }

    fn delete_segment(&mut self, number: u64) -> Result<(), Fault> {
        self.directory.delete_segment(number)
    }

    fn sync_directory(&mut self) -> Result<(), Fault> {
        self.directory.sync_directory()
    }

    fn shared(&mut self, words: usize) -> Result<Self::Shared, Fault> {
        self.directory.shared(words)
    }

    fn slots(&mut self, of: u64, block: u32, words: usize) -> Result<Option<Self::Shared>, Fault> {
        self.directory.slots(of, block, words)
    }

    fn me(&self) -> u64 {
        self.directory.me()
    }

    fn others(&self) -> Result<Vec<u64>, Fault> {
        self.directory.others()
    }

    fn forget(&mut self, other: u64) -> Result<(), Fault> {
        self.directory.forget(other)
    }

    fn lock(&mut self, which: Lock, how: How, wait: bool) -> Result<bool, Fault> {
        self.directory.lock(which, how, wait)
    }

    fn unlock(&mut self, which: Lock) -> Result<(), Fault> {
        self.directory.unlock(which)
    }

    fn wait(&self, word: usize, while_it_holds: u64, at_most: u64) -> Result<(), Fault> {
        self.directory.wait(word, while_it_holds, at_most)
    }

    fn wake(&self, word: usize) -> Result<(), Fault> {
        self.directory.wake(word)
    }

    fn now(&self) -> u64 {
        self.directory.now()
    }
}

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hardwood-sys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// How many segments the journal in `dir` has.
fn segments(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .expect("it is there")
        .filter(|entry| entry.as_ref().is_ok_and(|entry| entry.file_name().to_string_lossy().starts_with("journal-")))
        .count()
}

/// A commit that seals its segment asks one length more, the old segment's for room where its record does not fit by
/// what was known of it, and makes the next, which is a grow; the commit after it asks as any other, since what was
/// made is kept (W10). Counted from the first commit of a database made, over several seals. Written before the
/// run: in a release build one ask a commit, two more where it seals; in one with checks two, and three more.
///
/// Written before W11's run: a seal asks the old segment once more than a commit, as before, the grows asking
/// nothing more in a release build. Read: one more again, in both builds. The making of the next segment asks its
/// length to hand its grow (`Journal::make`), since another's failed seal may have made it already; that ask was
/// among [`GROW_ASKS`] while a grow of the data file asked one too, and stands apart now that it asks none. So a
/// seal asks two more than a commit.
#[test]
fn a_commit_that_seals_asks_the_old_segment_once_and_the_one_after_it_asks_as_any() {
    let dir = fresh("counted-seals");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    let mut each = Vec::new();
    for round in 0..40u32 {
        let (before, had) = (counts.read(), segments(&dir));
        hold.transact(|db| db.put(b"t", &key(round), &[round as u8; 100_000]).map(|_| ())).expect("it is committed");
        each.push((segments(&dir) - had, counts.read().since(before)));
    }
    let sealed = each.iter().filter(|(sealed, _)| *sealed > 0).count();
    assert!(sealed >= 3, "{sealed} seals: {each:#?}");
    for (round, (sealed, commit)) in each.iter().enumerate() {
        assert!(*sealed <= 1, "commit {round}: {each:#?}");
        assert_eq!(
            commit.asked - commit.copying,
            COMMIT_ASKS + 2 * *sealed as u64 + GROW_ASKS * commit.grows,
            "commit {round}: {each:#?}"
        );
    }
    assert!(
        each.windows(2).any(|pair| pair[0].0 == 1 && pair[1].0 == 0 && pair[1].1.grows == 0),
        "no commit after a seal was counted alone: {each:#?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn key(n: u32) -> Vec<u8> {
    format!("key-{n:08}").into_bytes()
}

/// A commit asked two files their length, whatever it writes (#380): the data file once as its write opens
/// (`Store::measure`), and the journal once as its record is appended. No write of it asks, each being within what
/// its open knows. Where it grows the data file it asked twice more, once by the store that finds no room and once
/// by the file that grows; since W9 the grow is handed what the store asked, and it asks once more ([`GROW_ASKS`]).
/// Written before W9's run: two asks a commit, three where it grows, in a release build; and as before in a build
/// with checks, whose grow asks again to hold what it was handed. Since W10 the journal keeps what it knows of a
/// segment's length and asks only where a record does not fit by it ([`COMMIT_ASKS`]). Written before W10's run:
/// one ask a commit and two where it grows, in a release build, and in a build with checks two and four, its
/// journal asking every time to hold the length it keeps. Since W11 the data file is not measured where the count of
/// takes of the writer lock is as this process's last take left it, and a grow is handed the length the store knows
/// ([`MOVED_ASKS`]). Written before W11's run: no ask a commit and none more where it grows, in a release build, and
/// one where another took the lock between; in a build with checks two and three, as many where another took it.
/// None here cuts a file or punches a hole.
///
/// A copy out of a file asks where no map covers what it reads. A commit's few reads are covered on Linux and
/// macOS and ask nothing; on Windows they are not, and each asks once: 5 asks a commit where 2 are read elsewhere
/// (run 48786777224). So the asks a copy made are counted apart: none where the map covers, and no more than one a
/// copy anywhere. Since W12 a copy within what its open knows asks nothing, map or none: written before W12's run,
/// no ask of a copy on Windows either, in a release build; one a copy there in a build with checks, which asks first.
///
/// Written before the run, for a commit that changes one row of a tree of 2,000: no ask; no grow, cut or punch; one
/// write to the journal; and the data file's changed pages, the row's leaf, its tree's root, the catalog's leaf and
/// one page of the space kept, in four writes or fewer of 16 KiB together; no sync, in a directory opened without
/// one. Read: two asks, the two above, which the figure had left out; two or three writes of 16,574 bytes, four
/// pages and a record of 190; the rest as written.
///
/// And a commit that changes every fifth row asks the same two. Written before the run: ten writes or more. Read:
/// three or four, of 288,032 bytes: 70 pages that lie one after another go out in one.
#[test]
fn a_commit_asks_the_data_file_and_the_journal_their_length_once_each_whatever_it_writes() {
    let dir = fresh("counted");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..ROWS).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    let mut each = Vec::new();
    for round in 0..6u8 {
        let before = counts.read();
        hold.transact(|db| db.put(b"t", &key(1_000), &[round; 100]).map(|_| ())).expect("it is committed");
        each.push(counts.read().since(before));
    }
    assert_eq!(hold.tree().get(At::Newest, b"t", &key(1_000)), Ok(Some(vec![5; 100])));
    for (round, commit) in each.iter().enumerate() {
        assert_eq!((commit.cuts, commit.punches), (0, 0), "commit {round}: {each:#?}");
        assert_eq!(commit.asked - commit.copying, COMMIT_ASKS + GROW_ASKS * commit.grows, "commit {round}: {each:#?}");
        assert!(commit.copying <= commit.copies, "commit {round}: {each:#?}");
        // Covered by a map, or within what the open knows (W12); a build with checks asks first where none covers.
        #[cfg(any(not(windows), not(debug_assertions)))]
        assert_eq!(commit.copying, 0, "commit {round}: {each:#?}");
        assert_eq!(commit.syncs, 0, "commit {round}: {each:#?}");
        assert!((2..=3).contains(&commit.writes), "commit {round}: {each:#?}");
        assert_eq!(commit.bytes, 4 * u64::from(PAGE) + 190, "commit {round}: {each:#?}");
    }
    let mut wide = Vec::new();
    for round in 0..3u8 {
        let before = counts.read();
        hold.transact(|db| (0..ROWS).step_by(5).try_for_each(|n| db.put(b"t", &key(n), &[round; 100]).map(|_| ())))
            .expect("it is committed");
        wide.push(counts.read().since(before));
    }
    for (round, commit) in wide.iter().enumerate() {
        assert!(commit.bytes >= 50 * u64::from(PAGE), "a wide commit {round} wrote little: {wide:#?}");
        assert!(commit.writes <= 4, "a wide commit {round}: {wide:#?}");
        assert_eq!((commit.cuts, commit.punches), (0, 0), "a wide commit {round}: {wide:#?}");
        assert_eq!(
            commit.asked - commit.copying,
            COMMIT_ASKS + GROW_ASKS * commit.grows,
            "a wide commit {round}: {wide:#?}"
        );
        assert!(commit.copying <= commit.copies, "a wide commit {round}: {wide:#?}");
        // Covered by a map, or within what the open knows (W12); a build with checks asks first where none covers.
        #[cfg(any(not(windows), not(debug_assertions)))]
        assert_eq!(commit.copying, 0, "a wide commit {round}: {wide:#?}");
    }
    let grown: u64 = each.iter().chain(&wide).map(|commit| commit.grows).sum();
    assert!(grown > 0, "no commit grew the file: the asks of a grow were not met");
    // Opened again, a process knows nothing of the segment it appends to: its first commit asks its length, and keeps
    // what it was answered (W10), so every commit after asks as one that made its segment. The first does more than
    // that, what an open leaves to its first write, and is not counted here.
    drop(hold);
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let mut hold =
        Hold::open(Counted { directory, counts: Arc::clone(&counts) }, WHICH, LEAST).expect("it is opened again");
    let mut opened = Vec::new();
    for round in 0..3u8 {
        let before = counts.read();
        hold.transact(|db| db.put(b"t", &key(1_001), &[round; 100]).map(|_| ())).expect("it is committed");
        opened.push(counts.read().since(before));
    }
    for (round, commit) in opened.iter().enumerate().skip(1) {
        assert_eq!(
            commit.asked - commit.copying,
            COMMIT_ASKS + GROW_ASKS * commit.grows,
            "commit {round} opened again: {opened:#?}"
        );
    }
    // Another takes the writer lock between two of its commits: the first after asks the data file once more, the
    // count of takes moved (W11), and the next asks as before. Each of the other's commits is counted with them, and
    // only this hold's are held here.
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let mut other =
        Hold::open(Counted { directory, counts: Arc::clone(&counts) }, WHICH, LEAST).expect("another joins");
    let mut moved = Vec::new();
    for round in 0..3u8 {
        other.transact(|db| db.put(b"t", &key(1_002), &[round; 100]).map(|_| ())).expect("the other commits");
        let before = counts.read();
        hold.transact(|db| db.put(b"t", &key(1_001), &[round; 100]).map(|_| ())).expect("it is committed");
        let after = counts.read().since(before);
        let before = counts.read();
        hold.transact(|db| db.put(b"t", &key(1_001), &[round; 100]).map(|_| ())).expect("it is committed");
        moved.push((after, counts.read().since(before)));
    }
    for (round, (after, again)) in moved.iter().enumerate() {
        assert_eq!(
            after.asked - after.copying,
            COMMIT_ASKS + MOVED_ASKS + GROW_ASKS * after.grows,
            "the commit after another's, {round}: {moved:#?}"
        );
        assert_eq!(
            again.asked - again.copying,
            COMMIT_ASKS + GROW_ASKS * again.grows,
            "the commit after that, {round}: {moved:#?}"
        );
    }
    drop(other);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a read through an open that writes nothing asks of the system once its pages are kept: the check of the
/// journal's checkpoints that ends it, and nothing of the data file. One get of a tree of 2,000 rows loaded in one
/// commit and synced, then `small` commits of one row, each synced before the next, and the writer closed.
///
/// Written before the run: three copies out of the journal, of under 300 bytes together, design.md's "one record
/// and eight bytes"; and an ask of a length for each copy, since a file read with no map asks before every copy
/// (`Handle::copy_out`).
///
/// Read: as written wherever a commit follows the load, three copies of 198 bytes, the last record and eight; and
/// with none after it, where no record vouches for a place, the whole journal, 252,257 bytes in eight copies.
///
/// Since D2c, every sync here leaves a record that vouches for what it made durable, 40 bytes, its header alone, and
/// that is the newest record a read finds. Written before the run: the vouch and eight bytes, 48, in two copies, at
/// every count of small commits, and at none the whole journal no longer, the load's sync vouching; with the check,
/// that and the whole journal with one copy and 40 bytes more for each vouch in it. Read: 48 bytes at every count, as
/// written, but in three copies, since a record is read as its length and then whole (`Reading::whole`), and four
/// bytes more say nothing follows: #389's 198 were 4, 190 and 4 the same way. And so with the check each vouch is two
/// copies and 44 bytes more, not one and 40.
///
/// Each copy asked the segment's length, three a read, until W12: a copy within what the open knows of the length asks
/// nothing, a segment being made whole before anything is written into it. Written before W12's run: no ask a read,
/// the copies and bytes as they were; and with the check one a copy, as before.
///
/// A build with checks reads more, and that is not what a read costs: there `Unlocked::check` reads the whole
/// journal again at every read, to hold what it read on to it. Counted at the system, as here, that reading is
/// among the copies, so the figures are held by build. (It was first read in such a build alone and taken for a
/// defect, 252 KiB a read; the kernel's writer said what it was.)
#[test]
fn a_read_that_writes_nothing_ends_by_reading_the_journal_and_asks_nothing_of_its_length() {
    /// Copies and bytes a read, by how many small commits follow the load.
    const READ: [(u64, u64); 4] = [(3, 48), (3, 48), (3, 48), (3, 48)];
    /// The same in a build with checks, the whole journal read again among them.
    const WITH_THE_CHECK: [(u64, u64); 4] = [(13, 252_349), (17, 252_587), (21, 252_825), (25, 253_063)];
    let figures = if cfg!(debug_assertions) { WITH_THE_CHECK } else { READ };
    for (small, today) in figures.into_iter().enumerate() {
        let dir = fresh("counted-reading");
        {
            let directory = Directory::open(&dir).expect("it opens");
            let mut hold = Hold::make(directory, PAGE, WHICH, LEAST, 1).expect("it is made");
            hold.transact(|db| (0..ROWS).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ())))
                .expect("it loads");
            hold.sync().expect("it syncs");
            for _ in 0..small {
                hold.transact(|db| db.put(b"t", &key(1_000), &[7; 100]).map(|_| ())).expect("it is committed");
                hold.sync().expect("it syncs");
            }
        }
        let counts = Arc::new(Counts::default());
        let directory = Directory::open_reading(&dir).expect("it opens");
        let system = Counted { directory, counts: Arc::clone(&counts) };
        let mut unlocked = Unlocked::open(system, WHICH, LEAST).expect("it opens");
        let mut each = Vec::new();
        for _ in 0..5 {
            let before = counts.read();
            let got = unlocked.read(|db| db.get(At::Writing, b"t", &key(1_000))).expect("it is read");
            assert_eq!(got, Some(vec![7; 100]));
            each.push(counts.read().since(before));
        }
        for (round, read) in each.iter().enumerate().skip(1) {
            assert_eq!(read.of_data, 0, "{small} small commits, read {round}: {each:#?}");
            // A copy within what the open knows asks nothing (W12); with the check, each asks first, the definition.
            let asks = if cfg!(debug_assertions) { read.copies } else { 0 };
            assert_eq!(read.asked, asks, "{small} small commits, read {round}: {each:#?}");
            assert_eq!((read.copies, read.copied), today, "{small} small commits, read {round}: {each:#?}");
            assert_eq!((read.writes, read.syncs, read.grows, read.cuts, read.punches), (0, 0, 0, 0, 0));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a commit that puts a large value whole writes, against the value's length: a reply's text of 18,800 bytes,
/// put again at every flush, over a tree of 2,000 rows.
///
/// Written before the run: the journal's record carries the value whole, 18,800 bytes and some 200 of its own; and
/// the data file takes the value's five pages and four of the tree and the space kept, nine pages, 36,864 bytes.
/// So the text goes out twice a put, some 55,900 bytes for 18,800.
///
/// Read: as written. 36,864 bytes to the data file and 18,890 to the journal, the value and 90 bytes: 55,754 for
/// 18,800, in two to four writes. LMDB writes the value once, in pages of 16 KiB.
///
/// And the work of a put, for the kernel's writer, who asked for the split before a piece. Written before the run:
/// two pages turned into rows, the branch the write changes under and the catalog's leaf; no page copied out of the
/// file; 60 asks of the allocator or fewer. Read, in a release build: one page turned into rows; three pages copied
/// out of the file, 12,288 bytes, every put; and some 500 asks of the allocator for some 350,000 bytes, nineteen
/// times the value. By size, in one put: 8 asks of 16 to 32 KiB, 145,568 bytes, the value copied seven or eight
/// times, and one of 32 KiB; 19 of a page's size, 81,744 bytes, two for each page written; 124 of 128 to 255 bytes,
/// 66 of 64 to 127 and 214 of under 16. The allocator's figures move by a few a put, so they are held to a range;
/// a build with checks asks twice as often, some 1,030 times for 570,000 bytes, and is held to its own.
///
/// With W13's first part, the value held once and shared: of the five whole copies a put made of its value (the put's
/// own, the leaf's held row, what was done, the list of what was done copied at the commit, and the value read back
/// as the leaf is built), the put's own is left. Written before: four asks and 75,200 bytes fewer, 131 to 147 asks
/// for 182,000 to 187,500 bytes where 135 to 151 for 257,500 to 262,500; the pages and the journal's bytes unmoved.
/// Read: 131 to 147 asks for 182,540 to 187,452 bytes, as written. A build with checks was written the same 75,200
/// fewer and asks 165,000 fewer, 607 to 645 times for 328,045 to 336,013 bytes: its checks copied the value too.
#[test]
fn a_large_value_put_whole_is_written_to_the_journal_and_to_the_data_file() {
    const TEXT: usize = 18_800;
    let dir = fresh("counted-whole");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..ROWS).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    let mut each = Vec::new();
    let mut work = Vec::new();
    for round in 0..6u8 {
        let text = vec![round; TEXT];
        let before = counts.read();
        let tree = hold.tree();
        let was = (tree.pages_as_rows(), tree.store().pages_read(), tree.store().structures_held(), asks());
        hold.transact(|db| db.put(b"t", &key(1_000), &text).map(|_| ())).expect("it is committed");
        let tree = hold.tree();
        let (allocations, allocated) = (asks().0 - was.3.0, asks().1 - was.3.1);
        work.push((
            tree.pages_as_rows() - was.0,
            tree.store().pages_read() - was.1,
            tree.store().structures_held() - was.2,
            allocations,
            allocated,
        ));
        each.push(counts.read().since(before));
    }
    // The work of a put, held as it is today: what the pieces that follow bring down.
    for (round, (as_rows, copied, held, allocations, allocated)) in work.iter().copied().enumerate() {
        // No page is held to its structure: what the put reads, the store laid (W26). One was. And none is made
        // rows: the branch the put goes through is held as its page (W39). One was. A build with checks copies the
        // leaf the put changed once more, to hold what the write noted of it to what it names (W6): the write took
        // the page out of what is kept (W37).
        let copies = if cfg!(debug_assertions) { 4 } else { 3 };
        assert_eq!((as_rows, copied, held), (0, copies, 0), "put {round}: {work:?}");
        // A build with checks asks six times as often, for its checks. W37 took a room or two from each, and by W39
        // the branch the put goes through is not made entries. Read on the two together, not written before: 98 to
        // 118 asks for 123,821 to 137,357 bytes, and with checks 677 to 722 for 339,341 to 357,037, the first put
        // asking least often.
        // W43: the value's pages and the leaf's are written from where they lie, and the room they were gathered
        // in is not asked for, 24,000 to 32,000 bytes: 99 to 118 asks for 91,669 to 105,205 bytes, and with checks
        // 678 to 722 for 307,189 to 324,885.
        let (asks, bytes) =
            if cfg!(debug_assertions) { (660..=740, 300_000..=332_000) } else { (93..=125, 88_000..=110_000) };
        let bytes = or_gathered(bytes, 33_000);
        assert!(asks.contains(&allocations), "put {round}: {work:?}");
        assert!(bytes.contains(&allocated), "put {round}: {work:?}");
    }
    for (round, commit) in each.iter().enumerate() {
        assert_eq!(commit.to_data, 9 * u64::from(PAGE), "commit {round}: {each:#?}");
        assert_eq!(commit.bytes - commit.to_data, TEXT as u64 + 90, "commit {round}: {each:#?}");
        assert!((2..=4).contains(&commit.writes), "commit {round}: {each:#?}");
        assert_eq!(commit.syncs, 0, "commit {round}: {each:#?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every leaf of a tree written by one commit, a row in ten put over itself the same size: what a leaf written asks
/// of the allocator, many times over, so that one ask more a leaf is outside what the figure moves by (W20). The
/// tree is 27 leaves under a root, and a leaf written goes to its parent under the separator the node read has, no
/// copy of it: with the copy, counting and writing, the commit asks 54 times more, where commit to commit it moves
/// by ten. Read: 3,674 to 3,684 in release, eighteen a row put, which is what the pieces that follow bring down;
/// and 3,624 to 3,633 with W24, the root's separators read into one buffer. With W13's first part a row's value is
/// shared where it was copied, which was not written before it: 3,228 to 3,238, some 400 fewer.
///
/// With W27, the row a change replaces hashed where it lies: a commit here puts over 202 rows that are there, and
/// each built the row's key and copied its value only to hash what the row had added. Written before: two asks
/// fewer a row, 404 a commit, 2,824 to 2,834; and the same 404 fewer in a build with checks, 24,938 to 24,974.
/// Read: 2,824 to 2,834, as written; with checks 24,936 to 24,972, 406 fewer. Written that no other count moves,
/// and missed: a reply flush that folds asks some 140 times fewer, 2,055 to 2,074. The plant that counted replacing
/// changes was read once after every flush had run and not flush by flush, so the folds' were not seen.
/// Corrected: a reply flush that does not fold asks 8 fewer too, 264 to 267, and the large put 5 or 6 fewer, 125 to
/// 142; both were taken as unmoved.
///
/// With W28, a put's tree and key held once and shared: a put or a delete cloned the tree's name and the key for what
/// was done, cloned both again to look in the keys done since the mark, and the commit cloned both again with the
/// list. Written before, counted section by section by a plant: five asks fewer for each of a commit's 200 puts, and
/// two more a write for the one tree's name and the set it is kept in: 998 fewer, 1,826 to 1,836, and 23,938 to
/// 23,974 with checks. A reply flush puts 3 keys and asks 11 to 13 fewer, 259 to 265; one that folds does 101, some
/// 500 fewer, 1,550 to 1,575, and 5,150 to 5,195 with checks; the large put 3 fewer, 128 to 144.
/// Read: every-leaf 1,826 to 1,836 and 23,938 to 23,974, as written; a flush that folds 1,557 to 1,576 and 5,153 to
/// 5,197, 498 fewer; a reply flush 11 fewer, 253 to 256, and the large put 3 fewer, 122 to 139, as written. What was
/// written as today's for those two was not: it was theirs before W27 (see the correction above).
///
/// With W30, what was under a key copied out only for what reads it: a put and a delete read nothing of it, and each
/// that found a value in a cell copied it into memory first. Written before, counted at each section's ends at
/// W28's head with the figures re-read there: 202 a commit here (its 200 puts and two of the catalog's), 1,624 to
/// 1,634, and 23,736 to 23,772 with checks; 4 a reply flush, 249 to 252; 39 a flush that folds, 1,518 to 1,537, and
/// 5,114 to 5,158 with checks; 2 the large put, 120 to 137; and forty puts of one key 40 fewer, 147 to 158.
/// Read: 1,624 to 1,634, 249 to 252, 1,518 to 1,537 and 153 to 158, as written. With checks 23,735 to 23,771 and 5,111
/// to 5,155, one and three fewer than written. The large put 119 to 137: its first asks 3 fewer, which the plant
/// had shown and was written as 2.
///
/// With W31, a tree the write has kept under the name it had: every change takes the tree out of the write's trees
/// and puts it back, and put it back under a copy of its name. Written before, counted at each section's ends at
/// W30's head: 199 fewer a commit here, 1,425 to 1,435, and 23,536 to 23,572 with checks; 98 a flush that folds,
/// 1,420 to 1,439, and 5,013 to 5,057 with checks; 1 a reply flush, 248 to 251; none the large put, 119 to 137;
/// and forty more puts of one key 40 fewer, 113 to 118.
/// Read: each as written, in both builds.
///
/// With what a commit stops using waiting in the runs it lies in: the 27 leaves and the root a commit here writes
/// again were written together by the commit before, so the 28 entries that waited, were said and were given back
/// one by one are a run or a few. Missed when it was written, and read by CI with checks first: 23,513 to 23,533.
/// Written before it is counted: none more in either build; in release 0 to 25 fewer, 1,400 to 1,435; with checks
/// 15 to 60 fewer, 23,490 to 23,540.
/// Read, each against master's round by round, sources touched and in a target of its own: in release 1,402 to 1,412,
/// 15 to 24 fewer; with checks 23,513 to 23,533, 23 to 39 fewer. Each as written.
#[test]
fn a_commit_that_writes_every_leaf_asks_the_allocator_for_no_copy_of_a_leaf_s_separator() {
    let dir = fresh("counted-every-leaf");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..ROWS).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    let mut each = Vec::new();
    for round in 0..8u8 {
        let was = asks();
        hold.transact(|db| (0..ROWS).step_by(10).try_for_each(|n| db.put(b"t", &key(n), &[round; 100]).map(|_| ())))
            .expect("it is committed");
        each.push(asks().0 - was.0);
    }
    // A build with checks asks seven times as often, for its checks, the pass over each page laid among them (W26).
    // W37: a room fewer for each leaf, the page read being the write's own to change.
    // W38 and W39: the root, written over the page it was read from at the 27 entries read and held as that page,
    // asks for its page and a vector of what its children came to. Read on the two together, not written before:
    // 1,334 to 1,344, and with checks 27,758 to 27,831, the checks laying each such branch by the writer as well and
    // finding what the commit stops using both ways.
    let often = if cfg!(debug_assertions) { 27_730..=27_860 } else { 1_325..=1_355 };
    assert!(each.iter().all(|asks| often.contains(asks)), "{each:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tree of 20,000 rows of a hundred bytes, some 700 leaves, in a file a commit made, and a store over it.
fn twenty_thousand(name: &str) -> (PathBuf, Hold<Counted>) {
    let dir = fresh(name);
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::new(Counts::default()) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..20_000).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    (dir, hold)
}

/// A leaf a write changes is copied into memory once (W37). It was copied twice: out of the file into room of its
/// own, which what the store keeps then shared with the write; and, at the write's first change of it, into room
/// only the write has. A leaf read to be changed is the write's from the first, and what is kept lets go of it: the
/// page is one a commit stops using, which nothing reads again.
///
/// Five hundred leaves, a row of each read and then put, in one write. Written before the change: 1,000 rooms and
/// some for the branches over them as it is, and after it 500 and those, no more than 540.
#[test]
fn a_leaf_a_write_changes_is_copied_into_memory_once() {
    let (dir, mut hold) = twenty_thousand("counted-changed-once");
    let asked = hold
        .transact(|db| {
            let was = rooms();
            for n in (0..20_000).step_by(40) {
                assert_eq!(db.get(At::Writing, b"t", &key(n))?.as_deref(), Some(&[7; 100][..]));
                db.put(b"t", &key(n), &[1; 100])?;
            }
            Ok(rooms() - was)
        })
        .expect("it is committed")
        .1;
    assert!((500..=540).contains(&asked), "{asked} rooms asked for, for 500 leaves read and changed");
    // And a leaf not yet held to its structure, which a write that reads it to change walks first: the same. A store
    // that believes nothing holds none, and a put with no get before it is the leaf's first reader.
    hold.tree().forget();
    let asked = hold
        .transact(|db| {
            let was = rooms();
            (0..20_000).step_by(40).try_for_each(|n| db.put(b"t", &key(n + 20), &[2; 100]).map(|_| ()))?;
            Ok(rooms() - was)
        })
        .expect("it is committed")
        .1;
    assert!((500..=540).contains(&asked), "{asked} rooms asked for, for 500 leaves changed that nothing had read");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A write keeps no room past it. The room a leaf was read into is the write's until it ends, and the room a commit
/// lays a page out in is held until the page is written, and each is then the allocator's again: the pages and rooms a
/// database that does nothing holds are those it keeps for a read and the one it has to give on (W37), however much its
/// writes wrote.
///
/// Each was kept for the next write for three days (W48), up to 4 MiB of each kind: these three writes then asked for
/// 519, 16 and 7 rooms, the clock said nothing of it, and elmdb's rebuild of an index held 8.4 MB more while it ran and
/// after it.
///
/// Five hundred leaves, a row put in each, three writes one after another. What is kept for a read is forgotten
/// before each count, so that what is counted is what is held beside it. Written before it was run: each write asks
/// for 1,000 to 1,100 rooms, as was read before W48, and leaves one room more than before it at most. Read: 1,030 and
/// 1,031, and none. With W48's rooms the same count reads 502 after the first write, and 505 with checks.
///
/// In a build with checks it reads two, after the first write as after the third, and neither can grow with a write. One
/// is the room to give on (W37), which what is forgotten leaves: the checks' reading of the commit's pages puts it
/// there. The other is no room: it is the list of which pages are kept, in their order, with space for 512 numbers of
/// eight bytes, a page's size by chance.
#[test]
fn a_write_keeps_no_room_past_it() {
    let (dir, mut hold) = twenty_thousand("counted-rooms-held");
    hold.tree().forget();
    let before = rooms_held();
    for round in 0..3u8 {
        let was = rooms();
        hold.transact(|db| {
            (0..20_000)
                .step_by(40)
                .try_for_each(|n| db.put(b"t", &key(n + u32::from(round)), &[round; 100]).map(|_| ()))
        })
        .expect("it is committed");
        let asked = rooms() - was;
        hold.tree().forget();
        let held = rooms_held() - before;
        // A build that checks itself lays each page again by the writer and reads each leaf again from the file, in
        // rooms of its own: 4,000 and more a write.
        let (often, most) = if cfg!(debug_assertions) { (1_000..=20_000, 2) } else { (1_000..=1_100, 0) };
        assert!(often.contains(&asked), "write {round} asked for {asked} rooms");
        assert!(held <= most, "{held} rooms more than before are held after write {round}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A branch a write copies, to change under it after a savepoint, asks for no numbers of its own (W41): the numbers
/// of a branch held as its page are of the page, which no copy changes, and every copy of the branch has the ones
/// any search under any of them made.
///
/// Forty rows put, one in a leaf, a savepoint, and the same forty put again: each leaf and each branch over them
/// is copied by the first change after the savepoint. Counted are the asks of the second forty puts, beside the
/// same with no savepoint.
#[test]
fn a_branch_copied_after_a_savepoint_asks_for_no_numbers_of_its_own() {
    let (dir, mut hold) = twenty_thousand("counted-numbers-shared");
    let mut each = Vec::new();
    for marked in [false, true, false, true] {
        let asked = hold
            .transact(|db| {
                (0..20_000).step_by(500).try_for_each(|n| db.put(b"t", &key(n), &[1; 100]).map(|_| ()))?;
                let mark = if marked { Some(db.savepoint()?) } else { None };
                let was = asks();
                (0..20_000).step_by(500).try_for_each(|n| db.put(b"t", &key(n), &[2; 100]).map(|_| ()))?;
                let asked = asks().0 - was.0;
                if let Some(mark) = mark {
                    db.release(mark)?;
                }
                Ok(asked)
            })
            .expect("it is committed")
            .1;
        each.push(asked);
    }
    // Three asks a put with no savepoint, 120, in either build. With one, 325 while each copy of a branch asked for
    // numbers of its own: 205 more, for the forty leaves copied and the branches over them. Written before the
    // change: one fewer for each branch copied, which of some 700 leaves under a root are between two and fifteen,
    // 190 to 203 more. Read: 196 more, nine branches copied, in either build.
    assert_eq!((each[0], each[2]), (120, 120), "{each:?}");
    assert_eq!((each[1], each[3]), (316, 316), "{each:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A scan inside a write, over a leaf the write has changed, is given each row where it lies (W45). Such a leaf is
/// held as its bytes, and a scan turned all of it into rows to give the few its range has: a key put together and a
/// value copied for every row of the leaf, each in room asked for, at every scan.
///
/// Forty rows put, one in a leaf, and then the three rows from each read by a scan that copies nothing out: counted
/// are the asks of the forty scans, and the bytes they ask for.
#[test]
fn a_scan_of_a_leaf_a_write_has_changed_asks_for_no_row_of_it() {
    use std::ops::Bound::{Excluded, Included};
    let (dir, mut hold) = twenty_thousand("counted-walked-where-it-lies");
    let ranges: Vec<_> = (0..20_000).step_by(500).map(|n| (Included(key(n)), Excluded(key(n + 3)))).collect();
    let (asked, given) = hold
        .transact(|db| {
            (0..20_000).step_by(500).try_for_each(|n| db.put(b"t", &key(n), &[1; 100]).map(|_| ()))?;
            let (was, mut given) = (asks(), (0, 0));
            for range in &ranges {
                for backward in [false, true] {
                    db.scan_with(At::Writing, b"t", range, backward, &mut |_, value| {
                        given = (given.0 + 1, given.1 + value.len());
                        true
                    })?;
                }
            }
            let now = asks();
            Ok(((now.0 - was.0, now.1 - was.1), given))
        })
        .expect("it is committed")
        .1;
    assert_eq!(given, (240, 24_000), "three rows a scan, each a hundred bytes");
    // As it was, every row of the leaf, some forty, its key and its value, at every scan: 6,256 asks, of 759,840
    // bytes in a build with checks and 759,200 in one without. Written before the change: nothing but the room a key
    // is put together in, which the first scan asks for and the rest are lent: one ask or none, of under 4,096 bytes.
    // Read: 82 asks, of 670 bytes, in either build. The bytes are as written and the asks are not: the room is
    // asked for and grown once, two asks, and each scan asks once for eight bytes that are none of the walk's.
    // Every read inside a write copies the tree it reads (`Db::fetch`), and a root that was read from a page has
    // the list of the pages it was read from, one number. I wrote the figure from the walk and did not read what a
    // scan asks before it walks.
    assert_eq!(asked, (82, 670), "asked for, by eighty scans of three rows");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run of pages is written from where its pages lie (W43). A commit asked for room as long as each run of pages
/// it wrote, copied every page of the run there and wrote that: a third copy of each page in memory, and an ask
/// as long as the run.
///
/// Five hundred leaves of a tree, a row of each put over, in one write: the commit writes them and the branches
/// over them, some two megabytes, to the end of a file with nothing free in it.
#[test]
fn a_run_of_pages_is_written_from_where_they_lie() {
    let dir = fresh("counted-run-where-it-lies");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..20_000).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    let (was, wrote, _) = (asks(), counts.read(), most_asked_at_once());
    hold.transact(|db| (0..20_000).step_by(40).try_for_each(|n| db.put(b"t", &key(n), &[1; 100]).map(|_| ())))
        .expect("it is committed");
    let (asked, most, written) = (asks().1 - was.1, most_asked_at_once(), counts.read());
    let (to_data, calls) = (written.to_data - wrote.to_data, written.writes - wrote.writes);
    // 512 pages in one run, one call for them and one for the journal's record, before and after.
    assert_eq!((to_data, calls), (512 * u64::from(PAGE), 2), "what the commit wrote, and in how many calls");
    // As it is, one ask is of the run's two megabytes, and a build without checks asks for 7,438,817 bytes in all.
    // Written before the change: no ask of a quarter of the run, and 2,097,152 bytes fewer, 5,341,665 and what
    // saying where 512 pages lie takes, under 5,360,000.
    if WRITES_PARTS {
        assert!(most < to_data / 4, "{most} bytes asked for at once, for a run of {to_data}");
        if !cfg!(debug_assertions) {
            assert!((5_300_000..5_360_000).contains(&asked), "{asked} bytes asked for");
        }
    } else {
        // Windows has no such call yet: the run is joined in room asked for once, as it was everywhere.
        assert_eq!(most, to_data, "bytes asked for at once, for a run of {to_data}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A page read into memory takes the room of the page it pushes out of what is kept (W37): no room is asked for,
/// and none is filled before the page is copied into it. What is kept is 256 leaves, so of 600 leaves read whole,
/// each by two gets one after the other, the first 256 ask for room and no other does but the first pushed out,
/// whose room is the first to be given on.
///
/// Written before the change: 600 rooms and some for the branches as it is, and after it no more than 280.
#[test]
fn a_page_read_takes_the_room_of_the_page_it_pushes_out() {
    let (dir, mut hold) = twenty_thousand("counted-room-given-on");
    let asked = hold
        .transact(|db| {
            let was = rooms();
            for n in (0..20_000).step_by(33).take(600) {
                // The first of a leaf is read by its parts, and the second whole, to be kept.
                for row in [n, n + 1] {
                    assert_eq!(db.get(At::Writing, b"t", &key(row))?.as_deref(), Some(&[7; 100][..]));
                }
            }
            Ok(rooms() - was)
        })
        .expect("it is read")
        .1;
    assert!((257..=280).contains(&asked), "{asked} rooms asked for, for 600 leaves read whole and 256 kept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A key put again in one write is said once, and a put of it again asks for no copy of the tree's name or of the
/// key: what was done and where the write looks for a key done again share the two the first put made (W28).
#[test]
fn a_key_put_again_in_one_write_asks_for_no_copy_of_it() {
    let key = |n: u32| format!("key-{n:08}").into_bytes();
    let dir = fresh("counted-put-again");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| (0..200).try_for_each(|n| db.put(b"t", &key(n), &[7; 100]).map(|_| ()))).expect("it loads");
    let mut each = Vec::new();
    for times in [1_u8, 41, 1, 41, 81] {
        let was = asks();
        hold.transact(|db| (0..times).try_for_each(|n| db.put(b"t", &key(100), &[n; 100]).map(|_| ())))
            .expect("it is committed");
        each.push(asks().0 - was.0);
    }
    // Forty puts more of the key are some five asks each, for the value and the change to the leaf, in either build:
    // 187 to 198 were read. With the tree's name and the key cloned for each, as they were, nine each: 347 to 362.
    // A page read takes the room of one let go of (W37), which is an ask fewer in some rounds and not in others.
    for fewer in [each[1], each[3]] {
        assert!((95..=125).contains(&(each[4] - fewer)), "{each:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn row_key(kind: &str, number: u64) -> Vec<u8> {
    [b"row/", kind.as_bytes(), b"/", &number.to_be_bytes()[..]].concat()
}

fn edge_keys(from: u64, to: u64) -> [Vec<u8>; 2] {
    let key = |side: &[u8], at: u64, other: u64| {
        [side, b"has_message_text/", &at.to_be_bytes()[..], b"/", &other.to_be_bytes()[..]].concat()
    };
    [key(b"edge/out/", from, to), key(b"edge/in/", to, from)]
}

/// A flush of a reply as the app writes one today (`Trace::streamed_reply_as_the_app_writes_it` of the measuring
/// program, by hand): the message read, a segment of what arrived put, and the two keys of its link; and at the
/// thirty-second segment the text so far put whole, the message put, and every segment and its link deleted. Over
/// 20,000 rows, as many links and 200 texts.
///
/// Written before the run, for a flush that does not fold: 8 to 10 pages to the data file, a leaf and its branches
/// in each of two trees, the catalog and the space kept; about 400 bytes to the journal. Read: 10 pages, as
/// written, and 300 bytes where about 400 were. What was not written and is the finding: to write those 40,960 bytes a flush asks the
/// allocator about 1,500 times for about 500,000 bytes, twelve times what it writes. It turns 5 pages into rows
/// and copies 9 out of the file. A flush that folds writes 15 or 16 pages and its text and 5,003 bytes to the
/// journal, and asks about 4,000 times for about a million bytes.
///
/// With W14, a branch gathering its children once, a flush that does not fold asks about 1,170 times for about
/// 360,000 bytes, nine times what it writes, and one that folds about 3,520 times for about 820,000. What holds the
/// asks is what the pieces that follow bring down (`docs/track.md`, W14), as the put's are held above.
///
/// With W17, a laid leaf written making no rows, about 815; and with W20, a fence borrowed from the node it came from
/// and pushed into its parent's vector, 450 to 473 where under 400 was written. What is left of that size is the
/// load's: a branch read into a node copies every separator out of its page, about 216 a flush here.
///
/// With W24, a branch's separators read into one buffer its entries share, 290 to 313 where under 290 was written:
/// 160 fewer, not 216, some of that size being other than separators. The bytes asked for rise by about 30,000 a
/// flush, the buffer being sized to what the keys can be and not to what they are.
///
/// With W21's first part, a run of pages gathered into a buffer asked for once at the run's length, 313,192 to
/// 351,280 bytes where 342,064 to 396,336 were asked: under 330,000 was written, a run taken for all ten pages of a
/// flush, and a flush's pages lie in several runs.
///
/// With W25, the pages a write still has pushed and sorted once where each was inserted into a set, 268 to 290
/// asks where 288 to 310 were asked: under 297 was written.
///
/// With every commit held until a checkpoint is published before the newest (#428), and none taken here, nothing a
/// flush stopped using was given out again: a flush laid its pages past the end of the file in two writes, ten pages
/// longer a flush, and what waited only grew, the chain of what a commit says of the space (`tree/chain.rs`) writing
/// its whole again at 11 pages by flush 3 and 15 by flush 61.
///
/// With young pages (#433) a page born since the newest checkpoint, or since the empty database where there is none,
/// waits for the readers alone: a flush lays its pages where the flush before let its own go, in four to seven writes,
/// and the file is no longer after it. Only a fold makes the file longer, by five pages and by two. Nothing waits long
/// enough for the chain's whole to grow, so every settled flush is ten pages, and what it asks for is what it asked
/// before #428: 274 to 290 times for 314,960 to 344,856 bytes.
/// A reply's flushes as the app writes them, over the load the tests of them share: whether each folds, how long the
/// text was, what the commit read and wrote, the first page never given out before it and after, and the work it did
/// (pages turned into rows, pages copied out of the file, pages held to their structure, asks and bytes asked). A
/// checkpoint is taken before every flush `checkpointed` says, and is not counted.
type Flushed = (bool, u64, Read, (u64, u64), (u64, u64, u64, u64, u64));

const MESSAGE: u64 = 10_000;
const FOLD: usize = 32;

fn reply_flushes(name: &str, flushes: usize, checkpointed: impl Fn(usize) -> bool) -> Vec<Flushed> {
    let dir = fresh(name);
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it is there").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    for thousand in 0..20u64 {
        hold.transact(|db| {
            (thousand * 1_000..(thousand + 1) * 1_000).try_for_each(|n| {
                db.put(b"rows", &row_key("message", n), &[7; 185])?;
                let [out, back] = edge_keys(n, n + 1);
                db.put(b"edges", &out, &[])?;
                db.put(b"edges", &back, &[])?;
                if n % 100 == 0 {
                    db.put(b"large", &[b"large/message/text/", &n.to_be_bytes()[..]].concat(), &[9; 18_800])?;
                }
                Ok(())
            })
        })
        .expect("it loads");
    }
    let (row, field) = (row_key("message", MESSAGE), [b"large/message/text/", &MESSAGE.to_be_bytes()[..]].concat());
    let mut text: Vec<u8> = Vec::new();
    let mut segments: Vec<u64> = Vec::new();
    let mut each = Vec::new();
    for flush in 0..flushes as u64 {
        if checkpointed(flush as usize) {
            hold.checkpoint().expect("it is taken");
        }
        let more = vec![flush as u8; 78];
        text.extend_from_slice(&more);
        let segment = 1_000_000 + flush;
        segments.push(segment);
        let folds = segments.len() >= FOLD;
        let before = counts.read();
        let tree = hold.tree();
        let was = (tree.pages_as_rows(), tree.store().pages_read(), tree.store().structures_held(), asks());
        let end = tree.store().end();
        hold.transact(|db| {
            db.get(At::Writing, b"rows", &row)?;
            db.put(b"rows", &row_key("segment", segment), &more)?;
            let [out, back] = edge_keys(MESSAGE, segment);
            db.put(b"edges", &out, &[])?;
            db.put(b"edges", &back, &[])?;
            if folds {
                db.get(At::Writing, b"large", &field)?;
                db.put(b"large", &field, &text)?;
                db.put(b"rows", &row, &[8; 185])?;
                for segment in &segments {
                    let [out, back] = edge_keys(MESSAGE, *segment);
                    db.delete(b"edges", &out)?;
                    db.delete(b"edges", &back)?;
                    db.delete(b"rows", &row_key("segment", *segment))?;
                }
            }
            Ok(())
        })
        .expect("it is committed");
        if folds {
            segments.clear();
        }
        let tree = hold.tree();
        let work = (
            tree.pages_as_rows() - was.0,
            tree.store().pages_read() - was.1,
            tree.store().structures_held() - was.2,
            asks().0 - was.3.0,
            asks().1 - was.3.1,
        );
        let ends = (end, tree.store().end());
        each.push((folds, text.len() as u64, counts.read().since(before), ends, work));
    }
    drop(hold);
    let _ = std::fs::remove_dir_all(&dir);
    each
}

/// What a reply's flush writes, does and asks for: the journal's bytes, the pages turned into rows and copied, and
/// how often and for how much the allocator is asked. A flush that folds is 15 or 16 pages; one that does not is 10.
/// With checkpoints behind it a flush's pages lie in more runs, what it is given having been let go by more than the
/// flush before it, and a run is a buffer asked for (W21): up to 318 asks where 290 were, and 364,200 bytes.
fn a_flush_is_as_counted(flush: usize, checkpointed: bool, flushed: Flushed) {
    let (folds, text, commit, _, (as_rows, copied, held, asks, asked)) = flushed;
    let (pages, journal) = (commit.to_data / u64::from(PAGE), commit.bytes - commit.to_data);
    assert_eq!(commit.to_data % u64::from(PAGE), 0, "flush {flush}");
    // A build with checks asks more than twice as often, for its checks.
    let checked = cfg!(debug_assertions);
    // W38: a branch written over the separators it was read with asks for its page and for nothing else, where
    // laying it asked for its parts, its cuts and its page: 185 to 200 asks a flush where 240 to 266 were, and
    // 1,350 to 1,370 where it folds.
    // W39: a branch a flush goes through is held as the page it was read from, and no entry is made of it: about
    // half the bytes are asked for, 151,467 to 193,539 a flush where 280,000 to 345,000 were, in 162 to 186 asks;
    // where it folds 521,090 to 549,786 where 660,000 to 720,000 were, in 1,347 to 1,356 asks. With checks more is
    // asked than was, each such branch being laid by the writer as well and made entries to be weighed: 2,244 to
    // 2,927 asks for 925,000 to 1,043,834 bytes, and 6,122 to 6,152 for 1,888,846 to 1,922,406 where it folds.
    // Read, not written before.
    let (often, bytes) = match (folds, checked, checkpointed) {
        // W37: a leaf read to be changed is copied into memory once, and a page read takes the room of one let go
        // of. Read on W37 and W39 together, not written before: 154 to 179 asks a flush for 115,115 to 185,267
        // bytes, and 1,335 to 1,343 for 463,522 to 502,642 where it folds; with checks 2,239 to 2,918 for 889,318 to
        // 1,006,826, and 6,112 to 6,140 for 1,839,502 to 1,885,398.
        // W41: a branch held as its page asks once more, for a number for each of its separators but the first's,
        // made when a search first comes to the separator, which was written before it: five asks a flush and 1,496
        // bytes, 159 to 184 asks for 116,611 to 186,763 bytes; where it folds seven and 2,112, 1,342 to 1,350 for
        // 465,634 to 504,754.
        // W43: a run of pages is written from where its pages lie, and the room a run was gathered in is not asked
        // for: a flush's ten pages lie in three to six runs, and those of more than a page were five to ten of them,
        // 20,000 to 40,000 bytes. Read: 159 to 183 asks for 87,915 to 146,043 bytes, and 1,341 to 1,347 for 409,954
        // to 455,954 where it folds; with checks 2,244 to 2,923 for 860,768 to 973,088, and 6,119 to 6,144 for
        // 1,792,214 to 1,834,614.
        // W46: what undoes a flush's changes of the space is kept in room the space has from the flush before, where
        // it was begun with none and grew by doubling. Read, not written before: three or four asks and some 6,000
        // bytes fewer a flush, 159 to 180 asks for 81,771 to 139,899 bytes, and 1,338 to 1,342 for 403,810 to
        // 449,810 where it folds; with checks 2,240 to 2,917 for 856,456 to 963,138, and 6,114 to 6,137 for
        // 1,783,934 to 1,828,278.
        (false, false, false) => (160..=185, 86_000..=116_000),
        (false, false, true) => (154..=190, 78_000..=146_000),
        (false, true, false) => (2_195..=2_975, 850_000..=980_000),
        (false, true, true) => (2_195..=2_975, 848_000..=988_000),
        // W27: some 140 asks fewer where a flush folds, which was not written before it.
        (true, false, false) => (1_335..=1_354, 402_000..=444_000),
        (true, false, true) => (1_335..=1_359, 398_000..=456_000),
        (true, true, false) => (6_097..=6_147, 1_778_000..=1_836_000),
        (true, true, true) => (6_097..=6_172, 1_774_000..=1_841_000),
    };
    // A build with checks reads each leaf the write read to change once more from the file, to hold what the write
    // noted of it to what it names (W6): the write took the page out of what is kept (W37).
    let checks_read = |leaves: u64| if checked { leaves } else { 0 };
    if folds {
        assert!((15..=16).contains(&pages), "flush {flush}: {pages} pages");
        assert_eq!(journal, text + 5_003, "flush {flush}");
        // And none made rows, where seven were: the branches it goes through are each held as its page (W39).
        assert_eq!((as_rows, copied, held), (0, 12 + checks_read(6), 0), "flush {flush}");
    } else {
        assert_eq!(pages, 10, "flush {flush}");
        assert_eq!(journal, 300, "flush {flush}");
        // None held to its structure, the store having laid what the flush reads (W26): two were. And none made
        // rows, the branches the flush goes through each held as its page (W39): five were.
        assert_eq!((as_rows, copied, held), (0, 9 + checks_read(3), 0), "flush {flush}");
    }
    // Where a run is joined to be written, a flush asks for its runs of more than a page as well: at most 42,000
    // bytes, and 59,000 where it folds, which is what W43 took from the most each of these asked.
    let bytes = or_gathered(bytes, if folds { 59_000 } else { 42_000 });
    assert!(often.contains(&asks), "flush {flush}: {asks} asks");
    assert!(bytes.contains(&asked), "flush {flush}: {asked} bytes asked");
}

#[test]
fn a_reply_flush_as_the_app_writes_it_asks_for_twelve_times_what_it_writes() {
    let each = reply_flushes("counted-reply", 2 * FOLD, |_| false);
    for (flush, flushed) in each.iter().copied().enumerate() {
        let (folds, _, commit, (before, after), _) = flushed;
        // Laid where the flush before let its own go, and the file no longer for it: only a fold has more to lay than
        // was let go, five pages at the most.
        assert!(after - before <= if folds { 5 } else { 0 }, "flush {flush}: {each:#?}");
        // The first two flushes, and the two after a fold, make the segments' and the links' places again; every one
        // between is the same.
        if flush % FOLD < 2 {
            continue;
        }
        let writes = if folds { 7..=8 } else { 4..=7 };
        assert!(writes.contains(&commit.writes), "flush {flush}: {each:#?}");
        a_flush_is_as_counted(flush, false, flushed);
    }
}

/// The flush above with checkpoints behind it, one before every eighth flush and, again, before every fifth.
///
/// A page a flush stops using that the newest checkpoint's tree has is not young: it waits until a checkpoint is
/// published before which nothing reads it, the second after. So the first flush after a checkpoint lets go what the
/// checkpoint has and lays its own afresh, and every flush after it in the window lays where the one before let go.
/// Written before the run: the file ten pages longer after each of the first two checkpoints and no longer after
/// the third, which gives back what the first held; a flush ten pages as it is with none taken. Read: nine or ten pages
/// and one after each of the first two, five at the first fold and one or two after it, 26 or 27 in all over 96 flushes
/// and none of it in the last 32, in which a fold and four checkpoints or six fall. With nothing young every flush's
/// ten pages wait for two checkpoints, and the file is longer by what two windows let go: 155 pages at every eighth.
#[test]
fn a_reply_flush_with_checkpoints_behind_it_makes_the_file_no_longer() {
    for every in [8, 5] {
        let each = reply_flushes("counted-reply-checkpointed", 3 * FOLD, |flush| flush % every == 0);
        for (flush, flushed) in each.iter().copied().enumerate() {
            let (_, _, commit, (before, after), _) = flushed;
            // What a flush lays is not what the window before it laid: a page the newest checkpoint has is not given
            // out, so the flush after each of the first two checkpoints lays past the end.
            if flush == 1 || flush == every + 1 {
                assert!((9..=10).contains(&(after - before)), "every {every}, flush {flush}: {each:#?}");
            }
            if flush >= 2 * FOLD {
                assert_eq!(after, before, "every {every}, flush {flush}: {each:#?}");
            }
            if flush % FOLD < 2 {
                continue;
            }
            assert!((2..=9).contains(&commit.writes), "every {every}, flush {flush}: {each:#?}");
            a_flush_is_as_counted(flush, true, flushed);
        }
        let (first, last) = (each[0].3.0, each[each.len() - 1].3.1);
        assert!((26..=27).contains(&(last - first)), "every {every}: {} pages longer: {each:#?}", last - first);
    }
}

/// What undoes a write's changes of the space is kept, from a mark, in room the space has from the mark before
/// (W46). Two hundred gives beside free extents are eight hundred changes to undo: a list that was begun with no
/// room at each mark and grew by doubling to some forty thousand bytes, every commit. After the first mark, kept or
/// gone back from, a mark asks for no room for it: the most asked for at once is a node of the ordered maps.
#[test]
fn what_undoes_a_write_s_changes_of_the_space_is_kept_in_room_the_space_has() {
    let mut space = Space::new();
    for at in 0..2_000 {
        space.give((at * 4, 2));
    }
    let mut most = [0; 4];
    for (round, most) in most.iter_mut().enumerate() {
        most_asked_at_once();
        space.mark();
        for at in 0..200 {
            space.give(((round as u64 * 200 + at) * 4 + 2, 1));
        }
        // The second mark is gone back from, and the others kept.
        if round == 1 {
            space.back()
        } else {
            space.keep()
        }
        *most = most_asked_at_once();
    }
    space.assert_whole();
    assert!(most[0] >= 800 * 32, "the first mark asks for room for its eight hundred changes: {most:?}");
    assert!(most[1..].iter().all(|most| *most < 1024), "the most asked for at once under each mark: {most:?}");
    // Room for more than four thousand changes is one long write's, and is not held by the writes after it: the
    // mark after such a write asks for its room as the first did.
    space.mark();
    for at in 800..2_000 {
        space.give((at * 4 + 2, 1));
    }
    space.keep();
    most_asked_at_once();
    space.mark();
    for at in 0..200 {
        space.give((at * 4 + 3, 1));
    }
    space.keep();
    let after = most_asked_at_once();
    assert!(after >= 800 * 32, "the mark after a long write asks for room of its own: {after}");
    space.assert_whole();
}

/// Checking a snapshot at the head does no journal work even under the writer lock.
#[test]
fn a_watch_and_an_upgrade_at_the_published_head_skip_the_journal() {
    let dir = fresh("at-head");
    let counts = Arc::new(Counts::default());
    let directory = Directory::open(&dir).expect("it opens").without_sync();
    let system = Counted { directory, counts: Arc::clone(&counts) };
    let mut hold = Hold::make(system, PAGE, WHICH, LEAST, 1).expect("it is made");
    for n in 0..32u8 {
        hold.transact(|tree| tree.put(b"t", b"k", &[n; 8192]).map(|_| ())).expect("it commits");
    }
    let mut reader = hold.read().expect("a snapshot");
    reader
        .read(|tree| {
            tree.track();
            tree.get(At::Newest, b"t", b"k").map(|_| ())
        })
        .expect("the key is read");
    let before = counts.read();
    let listings = counts.listings.load(Relaxed);
    assert_eq!(hold.changes(reader.seq()), Ok(Some(Vec::new())));
    hold.begin_from(reader, 1).expect("nothing changed");
    hold.tree().rollback(1).expect("the mark was preserved");
    hold.give_up().expect("the writer is released");
    let cost = counts.read().since(before);
    assert_eq!(cost.copies, cost.of_data, "no journal reads");
    assert_eq!(counts.listings.load(Relaxed), listings, "no segment listings");
    drop(hold);
    let _ = std::fs::remove_dir_all(dir);
}
