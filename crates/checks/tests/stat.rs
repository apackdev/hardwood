//! What `stat` and `verify` say of a database, held to its files as a walk that does not use the kernel reads them: every
//! page given out counted once, the reads counted with none of them marked, and every page the newest commit reaches
//! read from the file.

use std::collections::BTreeSet;
use std::ops::Bound;
use std::rc::Rc;
use std::sync::Mutex;

use crate::watched::{Call, Watched, Watcher};

use hardwood_checks::Drawn;
use hardwood_checks::walk::{chain_pages, pages_under, walk};
use hardwood_kernel::commit::{Error, Hold, Lease, Stat, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::system::{File as _, System as _};
use hardwood_kernel::tree;
use hardwood_sim::machine::{Machine, Name};

const WHICH: [u8; 16] = *b"stat and verify!";
const PAGE: u64 = 4096;

/// What stat says, held to the file: what it calls kept is what a walk of the newest commit reaches, with the pages that
/// say where its space is and those under the subtrees not yet taken apart; what is leased is the pages of the leases
/// not ended; and the journal is the bytes of its segments up to its tail.
fn counted<S: hardwood_kernel::system::System>(
    machine: &Machine,
    hold: &mut Hold<S>,
    leases: &[Lease],
    at: &str,
) -> Stat {
    let stat = hold.stat().unwrap_or_else(|failed| panic!("{at}: {failed:?}"));
    let file = machine.bytes(Name::Data).expect("there is data");
    let lock = hold.lock_file();
    let words = lock.words(lock.state().in_use);
    let newest = walk(&file, words.catalog).unwrap_or_else(|failed| panic!("{at}: {failed}"));
    let chain =
        words.space.map(|spill| chain_pages(&file, spill, PAGE).unwrap_or_else(|failed| panic!("{at}: {failed}")));
    let mut dropped = BTreeSet::new();
    for (_, child, level) in hold.tree().dropped().collect::<Vec<_>>() {
        dropped.extend(pages_under(&file, &child, level).unwrap_or_else(|failed| panic!("{at}: {failed}")));
    }
    let kept = newest.reached.len() + chain.unwrap_or_default().len() + dropped.len();
    assert_eq!(stat.kept, kept as u64, "{at}: {stat:?}");
    assert_eq!(stat.given_out, 1 + stat.kept + stat.free + stat.leased + stat.waiting, "{at}: {stat:?}");
    assert_eq!(stat.leased, leases.iter().map(Lease::pages).sum::<u64>(), "{at}: {stat:?}");
    assert_eq!(stat.dropped, hold.tree().dropped().count() as u64, "{at}");
    assert_eq!(stat.file_bytes, file.len() as u64, "{at}");
    assert_eq!(stat.page_size as u64, PAGE);
    let tail = hold.journal().tail();
    let segments: Vec<u64> = machine
        .names()
        .into_iter()
        .filter_map(|name| match name {
            Name::Segment(number) => Some(number),
            _ => None,
        })
        .collect();
    let before: u64 = segments
        .iter()
        .filter(|number| **number < tail.segment)
        .map(|number| machine.bytes(Name::Segment(*number)).expect("it is there").len() as u64)
        .sum();
    assert_eq!((stat.segments, stat.journal_bytes), (segments.len() as u64, before + tail.at), "{at}");
    stat
}

/// Rows put, put over, deleted, deleted by range and dropped with their trees, short and in pages of their own; values
/// leased and filled and not yet linked; reads held across commits; and checkpoints. After each step, every page given out
/// is counted once by stat, and what it calls kept is what the newest commit reaches.
// holds: stat.every-page-counted
#[test]
fn every_page_given_out_is_counted_once() {
    for seed in 0..6 {
        let machine = Machine::new();
        let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
        let mut drawn = Drawn::new(seed);
        let (mut leases, mut reads) = (Vec::new(), Vec::new());
        let mut most_waiting = 0;
        for step in 0..120 {
            let at = format!("seed {seed}, step {step}");
            match drawn.below(10) {
                0..=4 => {
                    let rows = 1 + drawn.below(60);
                    let (tree, from) = ([b't', b'0' + drawn.below(3) as u8], drawn.below(400));
                    let len = [8, 300, 3000, 9000, 70_000][drawn.below(5) as usize];
                    hold.transact(|db| {
                        for n in from..from + rows {
                            db.put(&tree, &n.to_be_bytes(), &vec![n as u8; len])?;
                        }
                        Ok(())
                    })
                    .unwrap_or_else(|failed| panic!("{at}: {failed:?}"));
                }
                5 => {
                    let (tree, from) = ([b't', b'0' + drawn.below(3) as u8], drawn.below(400));
                    let range = (
                        Bound::Included(from.to_be_bytes().to_vec()),
                        Bound::Excluded((from + 90).to_be_bytes().to_vec()),
                    );
                    hold.transact(|db| match db.delete_range(&tree, &range) {
                        Err(tree::Error::NoSuchTree) => Ok(0),
                        answer => answer,
                    })
                    .unwrap_or_else(|failed| panic!("{at}: {failed:?}"));
                }
                6 => {
                    let tree = [b't', b'0' + drawn.below(3) as u8];
                    hold.transact(|db| db.drop_tree(&tree)).unwrap_or_else(|failed| panic!("{at}: {failed:?}"));
                }
                7 => match hold.lease(1 + drawn.below(6)) {
                    Ok(lease) => {
                        hold.fill(&lease, 0, &[7; 100]).unwrap_or_else(|failed| panic!("{at}: {failed:?}"));
                        leases.push(lease);
                    }
                    Err(Error::NoLease) => {}
                    Err(failed) => panic!("{at}: {failed:?}"),
                },
                8 => match leases.pop() {
                    Some(lease) => hold.end_lease(lease).unwrap_or_else(|failed| panic!("{at}: {failed:?}")),
                    None => drop(hold.checkpoint().unwrap_or_else(|failed| panic!("{at}: {failed:?}"))),
                },
                _ => match (reads.len() < 3 && drawn.once_in(2), drawn.once_in(2)) {
                    (true, kept) => {
                        let read = if kept { hold.read_kept() } else { hold.read() };
                        reads.push(read.unwrap_or_else(|failed| panic!("{at}: {failed:?}")));
                    }
                    (false, _) => drop(reads.pop()),
                },
            }
            let stat = counted(&machine, &mut hold, &leases, &at);
            assert_eq!(stat.reads, reads.len() as u64, "{at}");
            most_waiting = most_waiting.max(stat.waiting);
        }
        assert!(most_waiting > 0, "seed {seed}: something waited");
    }
}

/// Reads of two processes, kept and not, are counted, with the oldest snapshot each kind holds and what commits after it
/// stopped using; a stat marks none of them expired, though their leases have run out, and writes and syncs nothing. A
/// writer's look then marks those it would.
// holds: stat.reads-counted
#[test]
fn reads_are_counted_and_none_is_marked() {
    #[derive(Default)]
    struct Counting(Mutex<u64>);
    impl Watcher for Counting {
        fn before(&self, call: Call) {
            if matches!(call, Call::Write | Call::Grow | Call::Punch | Call::Cut | Call::Sync | Call::SyncDirectory) {
                *self.0.lock().expect("held") += 1;
            }
        }
    }
    let machine = Machine::new();
    let by = Rc::new(Counting::default());
    let watched = Watched { inner: machine.process(), by: Rc::clone(&by) as Rc<dyn Watcher> };
    let mut hold = Hold::make(watched, PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    let mut other = Hold::open(machine.process(), WHICH, LEAST).expect("it joins");
    let put = |hold: &mut Hold<_>, n: u64| {
        hold.transact(|db| db.put(b"t", b"k", &vec![n as u8; 9000])).expect("it is committed").0
    };
    let first = put(&mut hold, 1);
    let mut read = hold.read().expect("it reads");
    let after = put(&mut hold, 2);
    let mut kept = other.read_kept().expect("it reads");
    let mut theirs = other.read().expect("it reads");
    assert_eq!((read.seq(), kept.seq(), theirs.seq()), (first, after, after));
    for n in 3..8 {
        put(&mut hold, n);
    }
    let stat = counted(&machine, &mut hold, &[], "five commits on");
    assert_eq!((stat.reads, stat.kept_reads), (3, 1), "{stat:?}");
    assert_eq!((stat.oldest_read, stat.oldest_kept), (Some(first), Some(after)), "{stat:?}");
    // What each commit stopped using, the value put over again and again among it, waits while a read of a commit before
    // it is held: those after the oldest read are held back by the reads, and of those, those after the kept read by it.
    assert!(stat.held_by_reads > stat.held_by_kept && stat.held_by_kept > 0, "{stat:?}");
    assert!(stat.held_by_reads <= stat.waiting, "{stat:?}");
    // Their leases run out, and stat marks none, nor writes nor syncs anything.
    machine.advance(10 * 60 * 1000);
    *by.0.lock().expect("held") = 0;
    for _ in 0..3 {
        assert_eq!(hold.stat(), Ok(stat), "nothing has changed");
    }
    assert_eq!(*by.0.lock().expect("held"), 0, "a stat writes and syncs nothing");
    assert!(
        read.read(|db| db.get(tree::At::Newest, b"t", b"k")).is_ok(),
        "a read whose lease ran out is not marked by a stat"
    );
    assert!(theirs.read(|db| db.get(tree::At::Newest, b"t", b"k")).is_ok());
    // The oldest read ended, what only it held back is held back by none, though no commit has let go of it yet.
    drop(read);
    let ended = hold.stat().expect("it is said");
    assert_eq!((ended.oldest_read, ended.held_by_reads, ended.waiting), (Some(after), stat.held_by_kept, stat.waiting));
    // A writer's look marks the reads behind the newest whose leases have run out, but for the kept one.
    put(&mut hold, 9);
    let stat = hold.stat().expect("it is said");
    assert_eq!((stat.reads, stat.kept_reads, stat.oldest_read, stat.oldest_kept), (1, 1, Some(after), Some(after)));
    assert_eq!(stat.held_by_reads, stat.held_by_kept, "{stat:?}");
    assert!(matches!(theirs.read(|db| db.get(tree::At::Newest, b"t", b"k")), Err(Error::Expired)));
    assert!(kept.read(|db| db.get(tree::At::Newest, b"t", b"k")).is_ok());
    drop((kept, theirs));
    put(&mut hold, 10);
    let stat = hold.stat().expect("it is said");
    assert_eq!((stat.reads, stat.held_by_reads, stat.held_by_kept, stat.oldest_read), (0, 0, 0, None), "{stat:?}");
}

/// Every page the newest commit reaches, of its catalog, its trees, its values and long keys, the head of a value among
/// them, and the pages that say where its space is, is read by verify from the file: a byte of any of them changed is
/// found, though the process had read the page before; and with the byte as it was, it verifies.
/// What waits under the commit a read holds is not held by it: the read reads that commit, not what it stopped using.
/// With no checkpoint every page is born young, so what young pages wait under is told apart from their mark.
// holds: stat.reads-counted
#[test]
fn what_waits_under_the_commit_a_read_holds_is_not_held_by_it() {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    for n in 0..2u8 {
        hold.transact(|db| db.put(b"t", b"k", &[n; 9000])).expect("it is committed");
    }
    let read = hold.read().expect("it reads");
    let stat = counted(&machine, &mut hold, &[], "a read of the newest commit");
    assert_eq!(stat.oldest_read, Some(read.seq()), "{stat:?}");
    assert!(stat.waiting > 0, "{stat:?}");
    assert_eq!((stat.held_by_reads, stat.held_by_kept), (0, 0), "{stat:?}");
    drop(read);
}

// holds: verify.every-page-read
#[test]
fn a_byte_changed_in_any_page_the_newest_commit_reaches_is_found() {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    for tree in [&b"a"[..], b"b"] {
        hold.transact(|db| {
            for n in 0u64..400 {
                db.put(tree, &n.to_be_bytes(), &[n as u8; 40])?;
            }
            db.put(tree, &[b'k'; 3000], b"a long key")?;
            db.put(tree, b"spilled", &[3; 9000])?;
            db.put(tree, b"headed", &(0..30_000u32).map(|n| n as u8).collect::<Vec<_>>())
        })
        .expect("it is committed");
        // Grown in a later write, it has a head that lists its runs.
        hold.transact(|db| db.append(tree, b"headed", &[5; 20_000])).expect("it is committed");
    }
    hold.checkpoint().expect("it is taken");
    hold.transact(|db| db.put(b"a", b"after", b"the checkpoint")).expect("it is committed");
    // Everything read once, so that what the process holds is the pages as they were.
    let whole = hold.verify().expect("it verifies");
    let file = machine.bytes(Name::Data).expect("there is data");
    let lock = hold.lock_file();
    let words = lock.words(lock.state().in_use);
    let newest = walk(&file, words.catalog).expect("it is walked");
    let chain = chain_pages(&file, words.space.expect("a commit says its space"), PAGE).expect("it is read");
    let pages: BTreeSet<u64> = newest.reached.iter().copied().chain(chain.iter().copied()).collect();
    let runs: u64 = newest.runs.iter().map(|(_, pages)| pages).sum();
    let heads = newest.reached.len() as u64 - newest.leaves - newest.branches - runs;
    assert!(newest.branches > 0 && runs > 0 && heads > 0 && !chain.is_empty(), "{heads} heads: {newest:?}");
    assert_eq!(whole.pages, pages.len() as u64, "{whole:?}");
    let mut writer = machine.process();
    let mut data = writer.data().expect("there is data");
    for page in pages {
        let at = page * PAGE;
        let was = file[at as usize];
        data.write(at, &[was ^ 0x10]).expect("it is written");
        let found = hold.verify();
        assert!(
            matches!(found, Err(Error::Tree(tree::Error::Store(_) | tree::Error::NotTheTree(_)))),
            "page {page}: {found:?}"
        );
        data.write(at, &[was]).expect("it is written");
        assert_eq!(hold.verify(), Ok(whole), "page {page}, as it was");
    }
    let me = writer.me();
    machine.kill(me);
}

/// An open that writes nothing verifies the checkpoint it stands on, every page of it read from the file and held to
/// what the checkpoint's record says, whatever was committed after it: a byte of any of its pages changed after the open
/// is found, and with the byte as it was, it verifies.
// holds: verify.every-page-read
#[test]
fn an_open_that_writes_nothing_verifies_the_checkpoint_it_stands_on() {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| {
        for n in 0u64..300 {
            db.put(b"t", &n.to_be_bytes(), &[n as u8; 60])?;
        }
        db.put(b"t", b"spilled", &[9; 12_000]).map(|_| ())
    })
    .expect("it is committed");
    let checkpoint = hold.checkpoint().expect("it is taken").expect("there is one");
    let file = machine.bytes(Name::Data).expect("there is data");
    let lock = hold.lock_file();
    let words = lock.words(lock.state().in_use);
    assert_eq!(words.committed, checkpoint);
    let walked = walk(&file, words.catalog).expect("it is walked");
    let chain = chain_pages(&file, words.space.expect("a commit says its space"), PAGE).expect("it is read");
    let pages: BTreeSet<u64> = walked.reached.iter().copied().chain(chain).collect();
    hold.transact(|db| db.put(b"t", b"after", b"the checkpoint")).expect("it is committed");
    let mut unlocked = Unlocked::open(machine.process(), WHICH, LEAST).expect("it opens");
    let whole = unlocked.verify().expect("it verifies");
    assert_eq!((unlocked.on(), whole.seq), (checkpoint, checkpoint));
    assert_eq!(whole.pages, pages.len() as u64);
    assert_eq!(whole.visible, unlocked.seq());
    assert!(whole.visible > whole.seq);
    let mut writer = machine.process();
    let mut data = writer.data().expect("there is data");
    for page in pages {
        let at = page * PAGE;
        let was = file[at as usize];
        data.write(at, &[was ^ 0x10]).expect("it is written");
        let found = unlocked.verify();
        assert!(
            matches!(found, Err(Error::Tree(tree::Error::Store(_) | tree::Error::NotTheTree(_)))),
            "page {page}: {found:?}"
        );
        data.write(at, &[was]).expect("it is written");
        assert_eq!(unlocked.verify(), Ok(whole), "page {page}, as it was");
    }
    let me = writer.me();
    machine.kill(me);
}
