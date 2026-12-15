//! An open that writes nothing (`open.writes-nothing`; `docs/design.md`, Read-only media; `models::read_only`), held to
//! what the writers left by seeded runs on the simulated machine.
//!
//! A writer commits, syncs, takes checkpoints, is killed without closing, and loses its power, and another opens and
//! goes on. Opens through a mount that is read-only come at any point of that, some with no writer alive, and are read
//! later, some with the writer going on in the middle of the read. What each is to be answered is kept beside the
//! run: the rows of the commit it opened on, while its checkpoint is the newest or the one before; that it expired,
//! once two have passed it, whatever it met; and damage, where pages were written wrong under a checkpoint that is
//! one of those two. Every call that would change the directory or a file is refused by the mount and counted, and
//! none is asked for.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Bound;
use std::rc::Rc;

use hardwood_checks::Drawn;
use hardwood_format::PageNumber;
use hardwood_format::hash::Blake3;
use hardwood_format::leaf::Spill;
use hardwood_format::seq::Seq;
use hardwood_kernel::commit::{Error, Hold, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::store;
use hardwood_kernel::system::{Fault, File, How, Lock, System};
use hardwood_kernel::tree::{self, At};
use hardwood_sim::machine::{Machine, Process};

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;
const TREE: &[u8] = b"t";
const KEYS: u64 = 60;

/// What a file system mounted read-only answers a call that would change it: `EROFS`.
const READ_ONLY: Fault = Fault::Io(30);

/// Each call refused, by name, and how many times it was asked for.
type Asked = Rc<RefCell<BTreeMap<&'static str, u64>>>;

fn refused<T>(asked: &Asked, call: &'static str) -> Result<T, Fault> {
    *asked.borrow_mut().entry(call).or_default() += 1;
    Err(READ_ONLY)
}

/// A process that sees the database's directory through a mount that is read-only.
struct Mounted {
    process: Process,
    asked: Asked,
}

/// A file of that mount: read as it is, and never changed.
struct Seen {
    file: <Process as System>::File,
    asked: Asked,
}

impl File for Seen {
    fn len(&self) -> u64 {
        self.file.len()
    }
    fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
        self.file.copy_out(at, into)
    }
    fn compare(&self, at: u64, len: usize, with: &[u8]) -> Result<Ordering, Fault> {
        self.file.compare(at, len, with)
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), Fault> {
        refused(&self.asked, "write")
    }
    fn grow(&mut self, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "grow")
    }
    fn punch(&mut self, _: u64, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "punch")
    }
    fn cut(&mut self, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "cut")
    }
    fn sync(&mut self) -> Result<(), Fault> {
        refused(&self.asked, "sync")
    }
    fn syncs(&self) -> bool {
        self.file.syncs()
    }
}

impl System for Mounted {
    type File = Seen;
    type Shared = <Process as System>::Shared;

    fn data(&mut self) -> Result<Seen, Fault> {
        Ok(Seen { file: self.process.data()?, asked: Rc::clone(&self.asked) })
    }
    fn segments(&self) -> Result<Vec<u64>, Fault> {
        self.process.segments()
    }
    fn segment(&mut self, number: u64, make: bool) -> Result<Option<Seen>, Fault> {
        if make {
            return refused(&self.asked, "segment made");
        }
        Ok(self.process.segment(number, false)?.map(|file| Seen { file, asked: Rc::clone(&self.asked) }))
    }
    fn delete_segment(&mut self, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "delete_segment")
    }
    fn sync_directory(&mut self) -> Result<(), Fault> {
        refused(&self.asked, "sync_directory")
    }
    fn shared(&mut self, _: usize) -> Result<Self::Shared, Fault> {
        refused(&self.asked, "shared")
    }
    fn slots(&mut self, _: u64, _: u32, _: usize) -> Result<Option<Self::Shared>, Fault> {
        refused(&self.asked, "slots")
    }
    fn me(&self) -> u64 {
        self.process.me()
    }
    fn others(&self) -> Result<Vec<u64>, Fault> {
        refused(&self.asked, "others")
    }
    fn forget(&mut self, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "forget")
    }
    fn lock(&mut self, _: Lock, _: How, _: bool) -> Result<bool, Fault> {
        refused(&self.asked, "lock")
    }
    fn unlock(&mut self, _: Lock) -> Result<(), Fault> {
        refused(&self.asked, "unlock")
    }
    fn wait(&self, _: usize, _: u64, _: u64) -> Result<(), Fault> {
        refused(&self.asked, "wait")
    }
    fn wake(&self, _: usize) -> Result<(), Fault> {
        refused(&self.asked, "wake")
    }
    fn now(&self) -> u64 {
        self.process.now()
    }
}

type Rows = BTreeMap<Vec<u8>, Vec<u8>>;
type Pairs = Vec<(Vec<u8>, Vec<u8>)>;

/// What the writers left: the rows of each commit, the newest, the newest made durable, and each checkpoint taken.
struct Left {
    commits: BTreeMap<Seq, Rows>,
    newest: Seq,
    durable: Seq,
    checkpoints: Vec<Seq>,
}

impl Left {
    /// An epoch's own commit, its first: the rows are those of the commit before it.
    fn epoch_begun(&mut self, epoch: u32) {
        let rows = self.rows().clone();
        self.newest = Seq::new(epoch, 1);
        self.commits.insert(self.newest, rows);
    }

    fn rows(&self) -> &Rows {
        &self.commits[&self.newest]
    }

    /// Whether `on` is the newest checkpoint or the one before it: none taken is the empty database's.
    fn stands(&self, on: Seq) -> bool {
        let taken = self.checkpoints.len();
        let before = |back: usize| taken.checked_sub(back).map_or(Seq::NONE, |at| self.checkpoints[at]);
        on == before(1) || on == before(2)
    }
}

/// An open through the mount, and what was committed when it opened.
struct Open {
    unlocked: Unlocked<Mounted>,
    rows: Rows,
}

/// What the runs came to, to see that each case did.
#[derive(Debug, Default)]
struct Came {
    opens: u64,
    killed: u64,
    unpowered: u64,
    past_the_checkpoint: u64,
    answered: u64,
    answered_behind: u64,
    expired: u64,
    moved_during: u64,
    met_reuse: u64,
    damaged: u64,
}

fn key(n: u64) -> Vec<u8> {
    format!("k{n:03}").into_bytes()
}

/// A value: most short, some of pages of their own, which are read from the file at each read, and now and then one
/// too long for a record, which is staged.
fn value(drawn: &mut Drawn) -> Vec<u8> {
    let len = match drawn.below(40) {
        0 => 300 << 10,
        1..=15 => 3_000 + drawn.below(9_000),
        _ => drawn.below(400),
    };
    vec![drawn.below(256) as u8; usize::try_from(len).expect("it is small")]
}

fn commit(drawn: &mut Drawn, hold: &mut Hold<Process>, left: &mut Left) {
    let mut rows = left.rows().clone();
    let changes: Vec<(Vec<u8>, Option<Vec<u8>>)> =
        (0..1 + drawn.below(6)).map(|_| (key(drawn.below(KEYS)), (!drawn.once_in(5)).then(|| value(drawn)))).collect();
    let (seq, ()) = hold
        .transact(|db| {
            // The tree is made by the first put, so a delete is always of a tree that is there.
            db.put(TREE, b"always", b"there")?;
            for (key, value) in &changes {
                match value {
                    Some(value) => db.put(TREE, key, value).map(|_| ())?,
                    None => db.delete(TREE, key).map(|_| ())?,
                }
            }
            Ok(())
        })
        .expect("it is committed");
    rows.insert(b"always".to_vec(), b"there".to_vec());
    for (key, value) in changes {
        match value {
            Some(value) => rows.insert(key, value),
            None => rows.remove(&key),
        };
    }
    // The first write of a session begins its epoch, whose own commit comes before the write's and changes no row.
    if seq.epoch() > left.newest.epoch() {
        left.epoch_begun(seq.epoch());
    }
    left.newest = seq;
    left.commits.insert(seq, rows);
}

fn checkpoint(hold: &mut Hold<Process>, left: &mut Left) {
    if let Some(seq) = hold.checkpoint().expect("it is taken") {
        assert_eq!(seq, left.newest, "a checkpoint is of the newest commit");
        left.checkpoints.push(seq);
        left.durable = seq;
    }
}

/// One step of a writer: a commit, a sync or a checkpoint.
fn step(drawn: &mut Drawn, hold: &mut Hold<Process>, left: &mut Left) {
    match drawn.below(10) {
        0..=6 => commit(drawn, hold, left),
        7 => {
            // A sync begins the session's epoch where no write has.
            let durable = hold.sync().expect("it syncs");
            if durable.epoch() > left.newest.epoch() {
                left.epoch_begun(durable.epoch());
            }
            assert_eq!(durable, left.newest, "a sync is to the newest commit");
            left.durable = durable;
        }
        _ => checkpoint(hold, left),
    }
}

fn scan<F: File>(db: &mut tree::Db<F>, from: Bound<Vec<u8>>, to: Bound<Vec<u8>>) -> Result<Pairs, tree::Error> {
    match db.scan(At::Writing, TREE, &(from, to), false, usize::MAX) {
        // A database whose writer never made the tree has none.
        Err(tree::Error::NoSuchTree) => Ok(Vec::new()),
        rows => rows,
    }
}

/// Every row, in two scans, with `between` run between them.
fn read_all(open: &mut Open, between: impl FnOnce()) -> (Result<Pairs, Error>, bool) {
    let mut met = false;
    let read = open.unlocked.read(|db| {
        let first = scan(db, Bound::Unbounded, Bound::Excluded(key(KEYS / 2)));
        between();
        let second = scan(db, Bound::Included(key(KEYS / 2)), Bound::Unbounded);
        met = first.is_err() || second.is_err();
        let mut rows = first?;
        rows.extend(second?);
        Ok(rows)
    });
    (read, met)
}

fn damage(error: &Error) -> bool {
    matches!(
        error,
        Error::Tree(
            tree::Error::Store(store::Error::Damaged { .. } | store::Error::NotTheChild { .. })
                | tree::Error::NotTheTree(_)
        )
    )
}

/// Open through the mount, and hold what it opened on to what the writers left: a commit of theirs, no older than the
/// newest made durable, and the very newest where nothing was lost. A commit not durable may be read or not after a
/// loss of power.
fn opened(machine: &Machine, left: &Left, asked: &Asked, whole: bool, came: &mut Came) -> Result<Open, String> {
    let mounted = Mounted { process: machine.process(), asked: Rc::clone(asked) };
    let unlocked = Unlocked::open(mounted, WHICH, LEAST).map_err(|error| format!("it does not open: {error:?}"))?;
    let seq = unlocked.seq();
    if seq < left.durable || whole && seq != left.newest {
        return Err(format!("it reads {seq:?}, where the newest is {:?} and durable {:?}", left.newest, left.durable));
    }
    let rows = left.commits.get(&seq).ok_or_else(|| format!("it reads {seq:?}, which nobody committed"))?.clone();
    came.opens += 1;
    came.past_the_checkpoint += u64::from(unlocked.on() != seq);
    Ok(Open { unlocked, rows })
}

/// A tree built aside in another database, to be planted through an open.
fn built() -> tree::Planted {
    let mut db = tree::Db::create(hardwood_sim::Sim::new(), PAGE, WHICH).expect("it is made");
    db.begin().expect("no write is open");
    let mut load = db.load_inside(tree::Layout::default()).expect("a write is open");
    db.load_row(&mut load, b"a", b"row").expect("it is loaded");
    db.loaded(&mut load).expect("it is sealed").expect("it has a row")
}

/// Every kind of write tried through `open`, each of which is refused, of a commit it stands on or not: what would
/// only change what it holds in memory, and what would ask the file for pages. The reads after it are held to the
/// commit as those before it are, so one that was done in part would be seen.
fn refuses(open: &mut Open) -> Result<(), String> {
    let (planted, seq) = (built(), open.unlocked.seq());
    let there = Spill { len: 5_000, page: PageNumber::new(2).expect("two"), hash: Blake3::of(b"it"), head: false };
    let (long, all) = (vec![7; 2 << 20], (Bound::Unbounded, Bound::Unbounded));
    let mut tried: Vec<(&str, Result<(), tree::Error>)> = Vec::new();
    let mut begun = (Ok(()), Ok(()), Ok(()));
    // Whether the read itself is answered or expired is the next read's to hold.
    let _ = open.unlocked.read(|db| {
        tried = vec![
            ("a put of a key that is there", db.put(TREE, b"always", b"put over").map(|_| ())),
            ("a put of a key that is not", db.put(TREE, b"more", b"short").map(|_| ())),
            ("a put no record holds", db.put(TREE, b"more", &long).map(|_| ())),
            ("a put that makes a tree", db.put(b"another", b"more", b"short").map(|_| ())),
            ("an append", db.append(TREE, b"always", b"more").map(|_| ())),
            ("an append no record holds", db.append(TREE, b"always", &long).map(|_| ())),
            ("a delete", db.delete(TREE, b"always").map(|_| ())),
            ("a delete of a key that is not there", db.delete(TREE, b"more").map(|_| ())),
            ("a delete of every key", db.delete_range(TREE, &all).map(|_| ())),
            ("a put of what is not as it is expected", db.insert_if_absent(TREE, b"always", b"new").map(|_| ())),
            ("a key taken away if it is as expected", {
                db.compare_and_put(TREE, b"always", Some(b"there"), None).map(|_| ())
            }),
            ("a value linked", db.link(TREE, b"more", there).map(|_| ())),
            ("a tree planted", db.plant(b"another", &planted)),
            ("an epoch said to end", db.ended(1, 1)),
            ("a write said to maintain", db.maintains()),
            ("a later commit's number", db.go_on_as(seq)),
            ("a mark gone back to", db.rollback(1)),
            ("a mark taken away", db.release(1)),
            ("a tree made", db.create_tree(b"another", tree::Layout::default())),
            ("a tree dropped", db.drop_tree(TREE).map(|_| ())),
            ("a tree given another name", db.rename(TREE, b"another")),
            ("a tree swapped with itself", db.swap(TREE, TREE)),
            ("a tree built aside", db.load_inside(tree::Layout::default()).map(|_| ())),
            ("a mark", db.savepoint().map(|_| ())),
            ("a commit", db.commit().map(|_| ())),
            ("what it holds given up", db.abort()),
            ("a cursor moved", db.advance(b"who", None, seq)),
        ];
        begun = (db.begin(), db.begin_in_memory(seq), db.follow_root(seq, None).map(|_| ()));
        // And what it is asked to let go of, which answers nothing.
        db.abandon();
        Ok(())
    });
    if let Some((what, answer)) = tried.iter().find(|(_, answer)| *answer != Err(tree::Error::NoWrite)) {
        return Err(format!("{what} through it is answered {answer:?}"));
    }
    // It begins no write of the file, and no other in memory, and moves to no other commit.
    let due = (Err(tree::Error::Reading), Err(tree::Error::WriteOpen), Err(tree::Error::WriteOpen));
    if begun == due { Ok(()) } else { Err(format!("a write begun and a commit followed are answered {begun:?}")) }
}

/// Read `open`, with the writer going on in the middle where it is given, and hold the answer to what is due.
fn read(open: &mut Open, left: &mut Left, came: &mut Came, between: impl FnOnce(&mut Left)) -> Result<(), String> {
    let on = open.unlocked.on();
    let stood = left.stands(on);
    refuses(open)?;
    let (read, met) = read_all(open, || between(left));
    match (left.stands(on), read) {
        (true, Ok(rows)) if rows.iter().map(|(k, v)| (k, v)).eq(&open.rows) => {
            came.answered += 1;
            came.answered_behind += u64::from(left.checkpoints.last().is_some_and(|newest| *newest != on));
            Ok(())
        }
        (true, Ok(_)) => Err(format!("on {on:?}, which stands, it answers rows that are not its commit's")),
        (false, Err(Error::Expired)) => {
            came.expired += 1;
            came.moved_during += u64::from(stood);
            came.met_reuse += u64::from(met);
            Ok(())
        }
        (stands, Ok(_)) => Err(format!("on {on:?}, standing {stands}, it answers rows")),
        (stands, Err(error)) => Err(format!("on {on:?}, standing {stands}, it answers {error:?}")),
    }
}

/// One seed's run.
fn run(seed: u64, came: &mut Came) -> Result<(), String> {
    let mut drawn = Drawn::new(seed);
    let machine = Machine::new();
    let asked = Asked::default();
    let mut left = Left {
        commits: BTreeMap::from([(Seq::NONE, Rows::new())]),
        newest: Seq::NONE,
        durable: Seq::NONE,
        checkpoints: Vec::new(),
    };
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
    left.epoch_begun(1);
    let mut opens: Vec<Open> = Vec::new();
    for at in 0..60 {
        let said = |why: String| format!("seed {seed}, step {at}: {why}");
        match drawn.below(20) {
            0..=10 => step(&mut drawn, &mut hold, &mut left),
            11..=12 => opens.push(opened(&machine, &left, &asked, true, came).map_err(said)?),
            13..=15 if !opens.is_empty() => {
                let which = drawn.below(opens.len() as u64) as usize;
                read(&mut opens[which], &mut left, came, |_| {}).map_err(said)?;
            }
            16..=18 if !opens.is_empty() => {
                // The writer goes on in the middle of the read, and may take two checkpoints past it.
                let which = drawn.below(opens.len() as u64) as usize;
                let steps = 1 + drawn.below(16);
                read(&mut opens[which], &mut left, came, |left| {
                    for _ in 0..steps {
                        step(&mut drawn, &mut hold, left);
                    }
                })
                .map_err(said)?;
            }
            19 => {
                // The writer ends without closing: killed, or with the machine's power, when what is read through
                // the mount ends too.
                let me = hold.system().me();
                let unpowered = drawn.once_in(2);
                machine.kill(me);
                for (lock, of) in machine.held_by_the_dead() {
                    machine.let_go(lock, of);
                }
                machine.bury(me);
                drop(hold);
                if unpowered {
                    opens.clear();
                    machine.restart(drawn.number());
                }
                came.killed += u64::from(!unpowered);
                came.unpowered += u64::from(unpowered);
                // Read with no writer there, as a directory mounted read-only after it.
                let mut open = opened(&machine, &left, &asked, !unpowered, came).map_err(said)?;
                if unpowered {
                    left.newest = open.unlocked.seq();
                    left.durable = left.newest;
                    let newest = left.newest;
                    left.commits.retain(|seq, _| *seq <= newest);
                }
                read(&mut open, &mut left, came, |_| {}).map_err(said)?;
                opens.push(open);
                hold = Hold::open(machine.process(), WHICH, LEAST).expect("the next opens");
            }
            _ => {}
        }
    }
    // Every page but the first written wrong, with nothing of the writers moved: an open whose checkpoint stands
    // answers its rows, where it had them all, or damage, and one whose does not that it expired.
    let mut data = machine.process().data().expect("it is there");
    for page in 1..data.len() / u64::from(PAGE) {
        data.write(page * u64::from(PAGE), &[0xA5; PAGE as usize]).expect("it is written");
    }
    for open in &mut opens {
        let on = open.unlocked.on();
        match (left.stands(on), read_all(open, || {}).0) {
            (true, Ok(rows)) if rows.iter().map(|(k, v)| (k, v)).eq(&open.rows) => {}
            (true, Err(error)) if damage(&error) => came.damaged += 1,
            (false, Err(Error::Expired)) => {}
            (stands, read) => {
                return Err(format!(
                    "seed {seed}: pages written wrong, on {on:?}, standing {stands}: {:?}",
                    read.map(|rows| rows.len())
                ));
            }
        }
    }
    let me = hold.system().me();
    machine.kill(me);
    machine.bury(me);
    drop(hold);
    if asked.borrow().is_empty() { Ok(()) } else { Err(format!("seed {seed}: the mount was asked {asked:?}")) }
}

/// Every read through an open that writes nothing is answered the commit it opened on, that it expired, or damage, each
/// where it is due and never for another, and the mount is asked for no change. Each case the claim names came up.
// holds: open.writes-nothing
#[test]
fn an_open_that_writes_nothing_is_answered_its_commit_or_expiry_or_damage_each_where_it_is_due() {
    let mut came = Came::default();
    for seed in 0..60 {
        run(seed, &mut came).unwrap_or_else(|why| panic!("{why}"));
    }
    eprintln!("unlocked: {came:?}");
    let Came {
        opens,
        killed,
        unpowered,
        past_the_checkpoint,
        answered,
        answered_behind,
        expired,
        moved_during,
        met_reuse,
        damaged,
    } = came;
    for (what, times) in [
        ("an open", opens),
        ("a writer killed before its close", killed),
        ("a loss of power", unpowered),
        ("an open on a commit past its checkpoint", past_the_checkpoint),
        ("a read answered its commit", answered),
        ("a read answered past a newer checkpoint", answered_behind),
        ("a read answered that it expired", expired),
        ("a writer past a read in the middle of it", moved_during),
        ("a read that met a page given out again, answered that it expired", met_reuse),
        ("a read answered damage", damaged),
    ] {
        assert!(times >= 5, "{what} came {times} times");
    }
}
