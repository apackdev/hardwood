//! Opening, held by what an open does to the machine, whatever it says of itself: what it syncs and writes, and
//! whether it recovers, which is whether it stores into the lock file's words, since an open that joins stores
//! nothing there.

use crate::watched;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use hardwood_checks::Drawn;
use hardwood_kernel::commit::{Error, Hold, Unlocked};
use hardwood_kernel::journal::{self, LEAST};
use hardwood_kernel::store;
use hardwood_kernel::system::{File as _, How, Lock, System as _};
use hardwood_kernel::tree;
use hardwood_sim::machine::{Machine, Name, Process};
use hardwood_sim::schedule::{self, Deaths, Ended, Part};
use watched::{Call, Watched, Watcher};

const WHICH: [u8; 16] = *b"opened in order!";
const PAGE: u32 = 4096;

/// How many of each call were made.
#[derive(Default, Clone, Copy, Debug)]
struct Made {
    writes: u64,
    syncs: u64,
}

#[derive(Default)]
struct Counting(Mutex<Made>);

impl Counting {
    fn taken(&self) -> Made {
        std::mem::take(&mut *self.0.lock().expect("held"))
    }
}

impl Watcher for Counting {
    fn before(&self, call: Call) {
        let mut made = self.0.lock().expect("held");
        match call {
            Call::Write | Call::Grow | Call::Punch | Call::Cut => made.writes += 1,
            Call::Sync | Call::SyncDirectory => made.syncs += 1,
            _ => {}
        }
    }
}

fn put(hold: &mut Hold<Watched<Process>>, n: u64, len: usize) {
    hold.transact(|db| db.put(b"t", &n.to_be_bytes(), &vec![n as u8; len])).expect("it is committed");
}

/// A watched file's punch and cut are told as changes to it and made of the file inside: the cut shortens it, where a
/// file that did not pass it on would refuse.
#[test]
fn a_punch_and_a_cut_of_a_watched_file_are_told_and_made() {
    let machine = Machine::new();
    let by = Rc::new(Counting::default());
    let mut process = Watched { inner: machine.process(), by: Rc::clone(&by) as Rc<dyn Watcher> };
    let mut data = process.data().expect("made");
    data.grow(8192).expect("grown");
    data.write(0, &[7; 8192]).expect("written");
    by.taken();
    data.punch(0, 4096).expect("punched");
    data.cut(4096).expect("cut");
    assert_eq!(by.taken().writes, 2);
    assert_eq!(machine.bytes(hardwood_sim::machine::Name::Data), Some(vec![0; 4096]));
}

/// Databases left in every way a run leaves them, and then opened: by a process that joins, by one after every
/// process died, and by one after the power was lost. None of them syncs anything. Where every commit is of the
/// checkpoint, there is nothing to replay, and nothing is written; so is nothing by a process that joins.
// holds: open.syncs-nothing
#[test]
fn an_open_syncs_nothing_and_with_nothing_to_replay_it_writes_nothing() {
    let (mut replayed, mut whole, mut joined, mut wrote) = (0, 0, 0, 0);
    for seed in 0..60 {
        let mut drawn = Drawn::new(seed);
        let machine = Machine::new();
        machine.draw_from(seed);
        let by = Rc::new(Counting::default());
        let process = |machine: &Machine| Watched { inner: machine.process(), by: Rc::clone(&by) as Rc<dyn Watcher> };
        let mut hold = Hold::make(process(&machine), PAGE, WHICH, LEAST, 1).expect("it is made");
        let mut n = 0;
        for round in 0..8 {
            let at = format!("seed {seed}, round {round}");
            for _ in 0..drawn.below(12) {
                n += 1;
                // Now and then more than a segment holds, over a few commits.
                let len = if drawn.once_in(5) { 200 << 10 } else { 40 };
                put(&mut hold, n, len);
                if drawn.once_in(4) {
                    hold.sync().expect("it is synced");
                }
            }
            // Whether every commit made is of the checkpoint.
            let last = drawn.once_in(2);
            if last {
                hold.checkpoint().expect("a checkpoint is taken");
            }
            // One that joins.
            let _ = by.taken();
            let other = Hold::open(process(&machine), WHICH, LEAST).expect("it joins");
            let made = by.taken();
            assert_eq!((made.syncs, made.writes), (0, 0), "{at}: an open that joined");
            joined += 1;
            drop(other);
            let power = drawn.once_in(2);
            if power {
                drop(hold);
                machine.restart(drawn.number());
            } else {
                let me = hold.system().me();
                drop(hold);
                machine.kill(me);
            }
            // Those that joined are gone too.
            for number in machine.process().others().expect("they are listed") {
                machine.kill(number);
            }
            for (lock, of) in machine.held_by_the_dead() {
                machine.let_go(lock, of);
            }
            let _ = by.taken();
            hold = Hold::open(process(&machine), WHICH, LEAST).expect("it opens");
            let made = by.taken();
            assert_eq!(made.syncs, 0, "{at}: an open that recovered synced");
            if last {
                assert_eq!(made.writes, 0, "{at}: an open with nothing to replay wrote");
                whole += 1;
            } else {
                replayed += 1;
                wrote += usize::from(made.writes > 0);
            }
        }
    }
    assert!(joined > 400 && replayed > 100 && whole > 100, "{joined} {replayed} {whole}");
    // What the check is of: an open with something to replay does write, so a write would have been seen.
    assert!(wrote > 50, "{wrote} of {replayed} wrote");
}

/// What each process of a run is seen to do.
#[derive(Default)]
struct Seen {
    /// Those that have the database open: each from when it lets the recovery lock go to when it lets go.
    open: BTreeSet<u64>,
    /// The one that is recovering, from the first word it stores.
    recovering: Option<u64>,
    /// Whether a recovery has finished since the machine started.
    finished: bool,
    recoveries: u64,
    joins: u64,
    wrong: Option<String>,
}

/// One process's part in an open, told to what it shares with the others.
struct Opening {
    machine: Machine,
    me: u64,
    seen: Arc<Mutex<Seen>>,
    /// Whether it is opening, and whether it has stored a word of the lock file as it does.
    at: Mutex<(bool, bool)>,
}

impl Opening {
    fn closed(&self) {
        self.seen.lock().expect("held").open.remove(&self.me);
    }
}

impl Watcher for Opening {
    fn after(&self, call: Call) {
        let mut at = self.at.lock().expect("held");
        if !at.0 || !self.machine.is_alive(self.me) {
            return;
        }
        let mut seen = self.seen.lock().expect("held");
        let machine = self.machine.clone();
        match call {
            Call::Store(_) | Call::Swap(_) if !at.1 => {
                // A recovery begins: nobody has it open, and nobody else recovers. Its first word set is a store or
                // a swap; an add is a count bumped, as an opener does when it forgets a gone process, and is not one.
                at.1 = true;
                let (me, others) = (self.me, &seen.open);
                let there: Vec<u64> = others.iter().copied().filter(|other| machine.is_alive(*other)).collect();
                if !there.is_empty() {
                    seen.wrong = Some(format!("process {me} recovers while {there:?} have it open"));
                }
                if let Some(other) = seen.recovering.filter(|other| machine.is_alive(*other)) {
                    seen.wrong = Some(format!("process {me} recovers while {other} does"));
                }
                (seen.recovering, seen.finished) = (Some(me), false);
                seen.recoveries += 1;
            }
            // It has taken its own lock, which it does once it has recovered: a process that dies from here on is
            // one another may find there for a while, and join after.
            Call::Lock(Lock::Own, How::Exclusive) if at.1 => (seen.recovering, seen.finished) = (None, true),
            Call::Unlock(Lock::Recovery) => {
                // It has the database open: a recovery finished, its own or another's.
                at.0 = false;
                if !at.1 {
                    seen.joins += 1;
                    if !seen.finished {
                        seen.wrong = Some(format!("process {} joined what no recovery had finished", self.me));
                    }
                }
                seen.open.insert(self.me);
            }
            _ => {}
        }
    }
}

/// Processes that open, commit, close, and die at any call, all in an order drawn from a seed, and then the power
/// lost and more of them: a recovery runs only while nobody has the database open, one at a time, and nobody joins
/// but after one that finished since the machine last started.
// holds: open.recovers-or-joins
#[test]
fn a_process_recovers_only_where_nobody_is_there_and_joins_only_what_was_recovered() {
    let (mut recoveries, mut joins, mut died, mut opened) = (0, 0, 0, 0);
    for seed in 0..150 {
        let mut drawn = Drawn::new(seed);
        let machine = Machine::new();
        drop(Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made"));
        machine.restart(seed);
        let seen = Arc::new(Mutex::new(Seen::default()));
        for round in 0..4 {
            let at = format!("seed {seed}, round {round}");
            let parts: Vec<Part> = (0..5)
                .map(|_| {
                    let seen = Arc::clone(&seen);
                    let mut draws = Drawn::new(drawn.number());
                    Box::new(move |process: &mut Process| {
                        let (me, machine) = (process.me(), process.machine().clone());
                        // It starts late or early.
                        for _ in 0..draws.below(40) {
                            let _ = process.segments();
                        }
                        let by = Rc::new(Opening { machine: machine.clone(), me, seen, at: Mutex::new((true, false)) });
                        let watched = Watched { inner: process, by: Rc::clone(&by) as Rc<dyn Watcher> };
                        let mut hold = Hold::open(watched, WHICH, LEAST).expect("it opens");
                        for _ in 0..draws.below(4) {
                            hold.transact(|db| db.put(b"t", &me.to_be_bytes(), b"v")).expect("it is committed");
                        }
                        // It closes: it says so first, and its locks go as a process's do.
                        by.closed();
                        drop(hold);
                        machine.kill(me);
                    }) as Part
                })
                .collect();
            let deaths = Deaths::OneIn { one_in: 250, most: 3 };
            let outcome = schedule::run(&machine, drawn.number(), deaths, parts);
            let mut seen = seen.lock().expect("held");
            if let Some(wrong) = seen.wrong.take() {
                panic!("{at}: {wrong}");
            }
            assert_eq!(outcome.finding, None, "{at}");
            died += outcome.ended.values().filter(|ended| matches!(ended, Ended::Died(_))).count();
            opened += outcome.ended.values().filter(|ended| matches!(ended, Ended::Finished)).count();
            // The next round is of the machine as this one left it, with nobody there, or started again.
            seen.open.clear();
            seen.recovering = None;
            if drawn.once_in(2) {
                machine.restart(drawn.number());
                seen.finished = false;
            }
            recoveries += std::mem::take(&mut seen.recoveries);
            joins += std::mem::take(&mut seen.joins);
        }
    }
    assert!(recoveries > 500 && joins > 500 && died > 300 && opened > 1_000, "{recoveries} {joins} {died} {opened}");
}

/// What version an open says it does not read, if that is why it was refused.
fn version_refused<T>(opened: Result<T, Error>) -> Option<u32> {
    use hardwood_format::Malformed;
    match opened.err()? {
        Error::Tree(tree::Error::Store(store::Error::NotADatabase(Malformed::UnknownVersion(version))))
        | Error::Journal(journal::Error::Segment { why: Malformed::UnknownVersion(version), .. }) => Some(version),
        _ => None,
    }
}

/// A database is refused by the version of any one of its files: the data file, and each segment of the journal, the
/// newest and the oldest among them, and a newest with no record in it, which is how raising one begins. So is one whose
/// every process is gone, by each way of opening it, and by a making over it, which is what an open does that reads no
/// header; and the data file and every segment are as they were. A version older than any this build reads is refused as a
/// later one is.
// holds: format.a-later-version-is-named
#[test]
fn a_database_is_refused_by_the_version_of_any_one_file_of_it() {
    use hardwood_format::VERSION;
    use hardwood_format::hash::crc32c;
    use hardwood_format::journal as journal_format;
    const DISK: u64 = 64 << 20;

    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
    for n in 0..12u8 {
        hold.transact(|db| db.put(b"t", &[n], &vec![n; 300_000])).expect("it is committed");
    }
    drop(hold);
    let files = |machine: &Machine| -> Vec<(Name, Vec<u8>)> {
        let lasting = machine.names().into_iter().filter(|name| !matches!(name, Name::Own(_)));
        lasting.map(|name| (name, machine.bytes(name).expect("it is there"))).collect()
    };
    let before = files(&machine);
    let segments = before.iter().filter(|(name, _)| matches!(name, Name::Segment(_))).count();
    assert!(segments > 2, "a first, a last and one between: {segments}");
    let left = |files: &[(Name, Vec<u8>)]| Machine::left_with(files.iter().cloned(), machine.shared(), DISK);
    assert!(Hold::open(left(&before).process(), WHICH, LEAST).is_ok(), "as it was left, it opens");

    // A database just raised to a later version: the journal goes on in a segment with no record in it yet.
    let newest =
        before.iter().filter_map(|(name, _)| if let Name::Segment(of) = name { Some(*of) } else { None }).max();
    let mut made = journal_format::Segment { database: WHICH, number: newest.expect("there is one") + 1 }.to_bytes();
    made[8..12].copy_from_slice(&(VERSION + 1).to_le_bytes());
    let sum = crc32c(0, &made[..40]);
    made[40..].copy_from_slice(&sum.to_le_bytes());
    let mut segment = made.to_vec();
    segment.resize(LEAST as usize, 0);
    let mut raised = before.clone();
    raised.push((Name::Segment(newest.expect("there is one") + 1), segment));
    let machine = left(&raised);
    let read_only = version_refused(Unlocked::open(machine.process(), WHICH, LEAST));
    assert_eq!(read_only, Some(VERSION + 1), "just raised, opened to read");
    assert_eq!(version_refused(Hold::open(machine.process(), WHICH, LEAST)), Some(VERSION + 1), "just raised");
    assert!(files(&machine) == raised, "just raised: a file was changed");

    for nth in 0..before.len() {
        for version in [VERSION + 1, VERSION + 2, u32::MAX, VERSION - 1, 0] {
            let mut raised = before.clone();
            let (name, bytes) = &mut raised[nth];
            let name = *name;
            bytes[8..12].copy_from_slice(&version.to_le_bytes());
            let summed = if name == Name::Data { 32 } else { 40 };
            let sum = crc32c(0, &bytes[..summed]);
            bytes[summed..summed + 4].copy_from_slice(&sum.to_le_bytes());

            let machine = left(&raised);
            let read_only = version_refused(Unlocked::open(machine.process(), WHICH, LEAST));
            assert_eq!(read_only, Some(version), "{name:?}, opened to read");
            assert_eq!(version_refused(Hold::open(machine.process(), WHICH, LEAST)), Some(version), "{name:?}, opened");
            if name == Name::Data {
                let made = Hold::make(machine.process(), PAGE, *b"another database", LEAST, 1);
                assert_eq!(version_refused(made), Some(version), "made over");
            }
            assert!(files(&machine) == raised, "{name:?} of version {version}: a file was changed");
        }
    }
}

/// A reader without a lock is open as the database is raised, which nothing can know of it. From its first read after, it
/// is refused by the version the journal goes on in, whatever it reads, or expires once that segment is deleted, and is
/// never given its rows, nor told that the database is damaged; whether or not it knows that version's first record. So
/// is a process that joins one still there. Not raised, the same reader has its rows or expires.
// holds: format.a-later-version-is-named
#[test]
fn a_reader_open_as_a_database_is_raised_is_refused_by_its_version() {
    use hardwood_format::VERSION;
    use hardwood_format::hash::crc32c;

    // What is made of the segment the journal went on in, beneath the process that writes it.
    let raise = |machine: &Machine, number: u64, known: bool| {
        let mut file = machine.process().segment(number, false).expect("it is asked for").expect("it is there");
        let mut header = [0; 44];
        file.copy_out(0, &mut header).expect("it is read");
        header[8..12].copy_from_slice(&(VERSION + 1).to_le_bytes());
        let sum = crc32c(0, &header[..40]);
        header[40..].copy_from_slice(&sum.to_le_bytes());
        file.write(0, &header).expect("it is written");
        if !known {
            let mut len = [0; 4];
            file.copy_out(44, &mut len).expect("it is read");
            let mut record = vec![0; u32::from_le_bytes(len) as usize];
            file.copy_out(44, &mut record).expect("it is read");
            record[4..8].fill(0);
            record[8] = 200;
            let sum = crc32c(0, &record);
            record[4..8].copy_from_slice(&sum.to_le_bytes());
            file.write(44, &record).expect("it is written");
        }
    };
    for raised in [None, Some(false), Some(true)] {
        for (rows, len) in [(200u64, 900), (60, 6_000)] {
            let machine = Machine::new();
            let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
            let round = |hold: &mut Hold<Process>, round: u64| {
                for of in 0..4 {
                    hold.transact(|db| {
                        (0..rows)
                            .filter(|n| n % 4 == of)
                            .try_for_each(|n| db.put(b"t", &n.to_be_bytes(), &vec![(n + round) as u8; len]).map(drop))
                    })
                    .expect("it is committed");
                }
                hold.checkpoint().expect("it is taken");
            };
            round(&mut hold, 0);
            let mut reader = Unlocked::open(machine.process(), WHICH, LEAST).expect("it opens");
            let segments = |machine: &Machine| machine.process().segments().expect("they are listed");
            let before = *segments(&machine).last().expect("there is one");
            // Enough of it that the journal goes on into the next segment, before the first checkpoint since.
            for n in 0..4u8 {
                hold.transact(|db| db.put(b"more", &[n], &vec![n; 300_000])).expect("it is committed");
            }
            let (mut upto, mut refused, mut expired) = (before, 0, 0);
            for nth in 1..=8 {
                round(&mut hold, nth);
                // Each segment the journal went on into, with a record in it, as a later version makes them.
                let last = *segments(&machine).last().expect("there is one");
                assert!(last > before, "the journal went on into another segment");
                if let Some(known) = raised {
                    (upto + 1..=last).for_each(|number| raise(&machine, number, known));
                    upto = last;
                }
                let is_raised = raised.is_some();
                let at = format!("raised {raised:?}, {rows} rows of {len}, {nth} checkpoints since it opened");
                let read = reader.read(|db| {
                    db.keep_pages(1);
                    (0..rows).try_for_each(|n| {
                        let has = db.get(tree::At::Writing, b"t", &n.to_be_bytes())?;
                        assert_eq!(has, Some(vec![n as u8; len]), "{at}: row {n}");
                        Ok(())
                    })
                });
                match read {
                    Ok(()) => assert!(!is_raised, "{at}: it is not told"),
                    // Raised, once the segment it would go on into is deleted, as any reader left behind.
                    Err(Error::Expired) if !is_raised || refused > 0 => expired += 1,
                    refusal => {
                        let said = format!("{at}: {refusal:?}");
                        assert!(is_raised, "{said}");
                        assert_eq!(version_refused(refusal), Some(VERSION + 1), "{said}");
                        refused += 1;
                    }
                }
                if is_raised {
                    let joined = Hold::join(machine.process(), WHICH, LEAST, 1);
                    assert_eq!(version_refused(joined), Some(VERSION + 1), "{at}: joined");
                    let opened = Hold::open(machine.process(), WHICH, LEAST);
                    assert_eq!(version_refused(opened), Some(VERSION + 1), "{at}: opened {:?}", segments(&machine));
                }
            }
            let told = if raised.is_some() { refused > 1 && refused + expired == 8 } else { expired == 7 };
            assert!(told, "{raised:?}, {rows} rows of {len}: {refused} refused, {expired} expired");
        }
    }
}

/// The last record of a journal, with a kind no build has or with something after its end, its checksum made its own: it
/// follows the record before it, so it was written whole, and an open of either kind refuses the database by it, where it
/// would otherwise open without the commit and say nothing. The same record following another is what a session before
/// left past the end, and the journal ends at it.
// holds: journal.a-whole-record-is-no-end
#[test]
fn a_record_written_whole_that_no_build_knows_is_refused_and_is_no_end() {
    use hardwood_format::hash::crc32c;
    use hardwood_format::journal::Record;
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
    for n in 0..3u8 {
        hold.transact(|db| db.put(b"t", &[n], &[n; 100])).expect("it is committed");
    }
    // As a process killed leaves it: the last record is the last commit's.
    let files: Vec<_> = [Name::Data, Name::Segment(0)]
        .map(|name| (name, machine.bytes(name).expect("it is there")))
        .into_iter()
        .collect();
    let segment = &files[1].1;
    let (mut last, mut at) = (44, 44);
    while let Ok(record) = Record::read(&segment[at..]) {
        (last, at) = (at, at + record.bytes());
    }
    let left = |change: &dyn Fn(&mut [u8])| {
        let mut files = files.clone();
        let record = &mut files[1].1[last..at];
        change(record);
        record[4..8].fill(0);
        let sum = crc32c(0, record);
        record[4..8].copy_from_slice(&sum.to_le_bytes());
        Machine::left_with(files, None, 64 << 20)
    };
    let opened = |machine: &Machine| {
        let read = Unlocked::open(machine.process(), WHICH, LEAST).map(|unlocked| unlocked.seq());
        (read, Hold::open(machine.process(), WHICH, LEAST).map(|hold| hold.lock_file().committed()))
    };
    let newest = opened(&left(&|_| {})).0.expect("as it was left, it opens");
    let refusal = |opened: Result<_, Error>| matches!(opened, Err(Error::Journal(journal::Error::Record { .. })));
    let len = at - last;
    for (what, change) in [
        ("a kind there is not", &(|record: &mut [u8]| record[8] = 200) as &dyn Fn(&mut [u8])),
        ("a byte that is zero", &|record| record[9] = 1),
        ("an operation there is not", &|record| record[64] = 99),
        ("an operation cut short", &|record| record[65..69].copy_from_slice(&u32::MAX.to_le_bytes())),
    ] {
        assert!(len > 69, "it has an operation");
        let (read, hold) = opened(&left(change));
        assert!(refusal(read), "{what}, opened to read: {read:?}");
        assert!(refusal(hold), "{what}, opened to write");
        let (read, hold) = opened(&left(&|record| {
            change(record);
            record[24] ^= 1;
        }));
        assert!(read.is_ok_and(|seq| seq < newest), "{what}, after another record: {read:?}");
        assert!(hold.is_ok(), "{what}, after another record, opened to write");
    }
}
