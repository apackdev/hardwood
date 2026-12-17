//! A record that names pages can be replayed for as long as a recovery may start from before it, whatever the write that
//! made it did with those pages after.
//!
//! A value linked, a value put that is longer than a record holds and a tree planted are in the journal as the pages they
//! lie in. A replay does each operation of the transaction again, and some read what an operation before them named: an
//! append reads the value it grows, and a put or a delete reads the leaf of the planted tree it changes. So such a page
//! holds what it did until no recovery starts from before the transaction, though the transaction itself let go of it and
//! nothing was ever read from it by anyone else. Given out at once, it was written over by the commit that let go of it or
//! by one after, and the database did not open again.
//!
//! What is asked after each commit is what a recovery asks: every file read from the newest checkpoint on, with nothing
//! of what the writer has in memory.

use std::collections::BTreeMap;
use std::ops::Bound;

use hardwood_checks::Drawn;
use hardwood_format::catalog::Layout;
use hardwood_format::file;
use hardwood_kernel::commit::{Hold, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::tree::{self, At, Db, Planted, Range};
use hardwood_sim::machine::{Descriptor, Machine, Process};

const WHICH: file::Database = *b"named by records";
const PAGE: u64 = 4096;
const ALL: Range = (Bound::Unbounded, Bound::Unbounded);

type Rows = BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, Vec<u8>>>;

/// Every row of every tree, as `db` has them at `at`.
fn rows(db: &mut Db<Descriptor>, at: At) -> Result<Rows, tree::Error> {
    let mut trees = Rows::new();
    for name in db.trees(at)? {
        let rows = db.scan(at, &name, &ALL, false, usize::MAX)?;
        trees.insert(name, rows.into_iter().map(|(key, value)| (key.to_vec(), value.to_vec())).collect());
    }
    Ok(trees)
}

/// The database as its files alone say it is, is the one the writer has; and no page is lost for waiting.
fn replays(machine: &Machine, hold: &mut Hold<Process>, at: &str) {
    let newest = hold.lock_file().committed();
    let has = rows(hold.tree(), At::Newest).expect("the writer reads its own");
    let mut unlocked = Unlocked::open(machine.process(), WHICH, LEAST)
        .unwrap_or_else(|refused| panic!("{at}: it does not open again: {refused:?}"));
    assert_eq!(unlocked.seq(), newest, "{at}");
    let read = unlocked.read(|db| rows(db, At::Writing)).expect("it is read");
    assert!(read == has, "{at}: what is replayed is not what was committed");
    crate::links::somebodys(machine, hold, at);
}

/// What was durable is what a recovery that writes reads, once every process is killed: it lays what it replays in the
/// file, where `replays`, which writes nothing, does not. The hold it opens goes on in its place.
fn recovered(machine: &Machine, mut hold: Hold<Process>, at: &str) -> Hold<Process> {
    hold.sync().unwrap_or_else(|refused| panic!("{at}: it is not made durable: {refused:?}"));
    let has = rows(hold.tree(), At::Newest).expect("the writer reads its own");
    drop(hold);
    let next = machine.process().number();
    for me in 0..=next {
        if machine.is_alive(me) {
            machine.kill(me);
        }
    }
    for (held, who) in machine.held_by_the_dead() {
        machine.let_go(held, who);
    }
    let mut recovered = Hold::open(machine.process(), WHICH, LEAST)
        .unwrap_or_else(|refused| panic!("{at}: it does not open again: {refused:?}"));
    let read = rows(recovered.tree(), At::Newest)
        .unwrap_or_else(|refused| panic!("{at}: what was durable is not read: {refused:?}"));
    assert!(read == has, "{at}: what a recovery that writes reads is not what was durable");
    recovered
}

fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|n| (n as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

/// A database with a commit past each of its checkpoints, or none.
fn made(checkpoints: usize) -> (Machine, Hold<Process>) {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| db.put(b"t", b"before", &[1; 40])).expect("it is committed");
    for n in 0..checkpoints {
        hold.checkpoint().expect("it is taken");
        hold.transact(|db| db.put(b"t", b"past it", &[n as u8; 40])).expect("it is committed");
    }
    (machine, hold)
}

/// Commits that take whatever is free, of a page and of several, each followed by what a recovery asks.
fn and_after(machine: &Machine, hold: &mut Hold<Process>, at: &str) {
    replays(machine, hold, at);
    for n in 0..12u8 {
        let len = if n % 2 == 0 { 2_000 } else { 18_000 };
        hold.transact(|db| db.put(b"after", &[n], &bytes(len, n))).expect("it is committed");
        replays(machine, hold, &format!("{at}, {} commits after", n + 1));
    }
}

/// A tree of `n` rows built aside, some of them with a value in pages of its own.
fn loaded(hold: &mut Hold<Process>, n: u32) -> (Planted, Vec<hardwood_kernel::commit::Lease>) {
    let mut loading = hold.begin_load(Layout::default()).expect("it is begun");
    for n in 0..n {
        let len = if n % 70 == 0 { 3_000 } else { 60 };
        hold.load(&mut loading, &n.to_be_bytes(), &bytes(len, n as u8)).expect("it is loaded");
    }
    let planted = hold.loaded(&mut loading).expect("it is written").expect("it has rows");
    (planted, loading.into_leases())
}

// holds: durable.named-pages-stay
#[test]
fn a_value_linked_appended_to_and_let_go_of_in_one_write_replays() {
    type Then = fn(&mut Db<Descriptor>) -> Result<(), tree::Error>;
    let then: [(&str, Then); 5] = [
        ("kept", |_| Ok(())),
        ("deleted", |db| db.delete(b"big", b"v").map(drop)),
        ("put over", |db| db.put(b"big", b"v", b"small").map(drop)),
        ("renamed and dropped", |db| {
            db.rename(b"big", b"other")?;
            db.drop_tree(b"other").map(drop)
        }),
        ("renamed, appended to and deleted", |db| {
            db.rename(b"big", b"other")?;
            db.append(b"other", b"v", &bytes(5_000, 4))?;
            db.delete(b"other", b"v").map(drop)
        }),
    ];
    for checkpoints in [0, 1, 2] {
        // Under a page, a page, a byte more, and several with the last full and not.
        for len in [2_000, 4_096, 4_097, 20_000, 20_480] {
            for add in [0, 100, 6_000] {
                for (what, then) in then {
                    let at = format!("{checkpoints} checkpoints, {len} bytes linked, {add} appended, {what}");
                    let (machine, mut hold) = made(checkpoints);
                    let lease = hold.lease(5).expect("it is leased");
                    hold.fill(&lease, 0, &bytes(len, 7)).expect("it is filled");
                    let value = hold.sealed(&lease, len as u64).expect("it is sealed");
                    let written = hold.transact(|db| {
                        db.link(b"big", b"v", value)?;
                        if add > 0 {
                            db.append(b"big", b"v", &bytes(add, 9))?;
                        }
                        then(db)
                    });
                    written.unwrap_or_else(|refused| panic!("{at}: {refused:?}"));
                    and_after(&machine, &mut hold, &at);
                }
            }
        }
    }
}

// holds: durable.named-pages-stay
#[test]
fn a_value_longer_than_a_record_appended_to_and_let_go_of_in_one_write_replays() {
    for checkpoints in [0, 2] {
        for deleted in [false, true] {
            let at = format!("{checkpoints} checkpoints, deleted {deleted}");
            let (machine, mut hold) = made(checkpoints);
            let written = hold.transact(|db| {
                db.put(b"big", b"v", &bytes(1_200_000, 7))?;
                db.append(b"big", b"v", &bytes(100, 9))?;
                if deleted { db.delete(b"big", b"v").map(drop) } else { Ok(()) }
            });
            written.unwrap_or_else(|refused| panic!("{at}: {refused:?}"));
            and_after(&machine, &mut hold, &at);
        }
    }
}

// holds: durable.named-pages-stay
#[test]
fn a_tree_planted_and_changed_in_one_write_replays() {
    type Then = fn(&mut Db<Descriptor>) -> Result<(), tree::Error>;
    let key = |n: u32| n.to_be_bytes();
    let then: [(&str, Then); 5] = [
        ("kept", |_| Ok(())),
        ("put into", |db| {
            for n in (0..900u32).step_by(90) {
                db.put(b"p", &n.to_be_bytes(), b"new")?;
            }
            db.append(b"p", &70u32.to_be_bytes(), b"more").map(drop)
        }),
        ("cut into", |db| {
            let range =
                (Bound::Included(200u32.to_be_bytes().to_vec()), Bound::Excluded(701u32.to_be_bytes().to_vec()));
            db.delete_range(b"p", &range).map(drop)
        }),
        ("dropped", |db| db.drop_tree(b"p").map(drop)),
        ("put into, swapped and dropped", |db| {
            db.put(b"p", &5u32.to_be_bytes(), b"new")?;
            db.swap(b"p", b"t")?;
            db.drop_tree(b"t").map(drop)
        }),
    ];
    for checkpoints in [0, 1, 2] {
        for (what, then) in then {
            let at = format!("{checkpoints} checkpoints, {what}");
            let (machine, mut hold) = made(checkpoints);
            let (planted, leases) = loaded(&mut hold, 900);
            let written = hold.transact(|db| {
                db.plant(b"p", &planted)?;
                assert!(db.get(At::Writing, b"p", &key(899))?.is_some(), "the tree planted is there");
                then(db)
            });
            written.unwrap_or_else(|refused| panic!("{at}: {refused:?}"));
            leases.into_iter().for_each(|lease| hold.end_lease(lease).expect("it is ended"));
            and_after(&machine, &mut hold, &at);
        }
    }
}

/// A value linked and deleted in one write is free at once, and a value leased later and linked lies on its pages. A
/// recovery that writes replays the first write, whose tree pages would go where the first value was, and so over the
/// later value, were what a record ahead leased not held out of what the first write lets go of.
// holds: durable.named-pages-stay
#[test]
fn a_value_linked_and_let_go_of_whose_pages_a_later_link_names_replays() {
    let (machine, mut hold) = made(0);
    let filled = |hold: &mut Hold<Process>, pages: u64, with: u8| {
        let lease = hold.lease(pages).expect("it is leased");
        hold.fill(&lease, 0, &bytes((pages * PAGE) as usize, with)).expect("it is filled");
        let sealed = hold.sealed(&lease, pages * PAGE).expect("it is sealed");
        (lease, sealed)
    };
    let hole = hold.lease(3).expect("it is leased");
    let (lease, first) = filled(&mut hold, 2, 1);
    hold.end_lease(hole).expect("it ends");
    hold.transact(|db| {
        db.link(b"big", b"first", first)?;
        db.delete(b"big", b"first").map(drop)
    })
    .expect("it is committed");
    hold.end_lease(lease).expect("it ends");
    for (n, with) in [(&b"one"[..], 10), (b"two", 11), (b"last", 2)] {
        let (lease, value) = filled(&mut hold, if with == 2 { 2 } else { 1 }, with);
        hold.transact(|db| db.link(b"big", n, value).map(drop)).expect("it is committed");
        hold.end_lease(lease).expect("it ends");
    }
    drop(recovered(&machine, hold, "five commits, then a kill"));
}

/// Writes drawn, each of some operations on a few names and keys, and after each what a recovery asks.
fn drawn(seed: u64, writes: usize) {
    let mut drawn = Drawn::new(seed);
    let (machine, mut hold) = made(drawn.below(3) as usize);
    // One in two spills what it holds past a few pages, and takes back what it spilled for what it spills next.
    let bound = drawn.once_in(2).then(|| 1 + drawn.below(8) as usize);
    if let Some(bound) = bound {
        hold.tree().set_bound(bound);
    }
    for write in 0..writes {
        // What the write may name: values filled and a tree built aside, before it begins.
        let mut values = Vec::new();
        let mut leases = Vec::new();
        for _ in 0..drawn.below(3) {
            let len = [1_500, 4_096, 5_000, 12_288, 20_000][drawn.below(5) as usize];
            let lease = hold.lease(5).expect("it is leased");
            hold.fill(&lease, 0, &bytes(len, drawn.number() as u8)).expect("it is filled");
            values.push(hold.sealed(&lease, len as u64).expect("it is sealed"));
            leases.push(lease);
        }
        let mut planted = None;
        if drawn.once_in(4) {
            let (tree, held) = loaded(&mut hold, 100 + drawn.below(500) as u32);
            planted = Some(tree);
            leases.extend(held);
        }
        let mut did = Vec::new();
        let written = hold.transact(|db| {
            let mut mark = None;
            for _ in 0..1 + drawn.below(9) {
                let tree: &[u8] = [&b"t"[..], b"u", b"v"][drawn.below(3) as usize];
                let other: &[u8] = [&b"t"[..], b"u", b"v"][drawn.below(3) as usize];
                let key = (drawn.below(8) as u32 * 70).to_be_bytes();
                let n = drawn.below(14);
                did.push((n, tree[0], other[0], key[3]));
                match n {
                    0 | 1 if !values.is_empty() => drop(db.link(tree, &key, values.pop().expect("there is one"))?),
                    2..=4 => {
                        let len = [40, 900, 3_000, 9_000][drawn.below(4) as usize];
                        db.append(tree, &key, &bytes(len, 3))?;
                    }
                    5 | 6 => drop(db.put(tree, &key, &bytes([30, 800, 6_000][drawn.below(3) as usize], 5))?),
                    7 => drop(db.delete(tree, &key)?),
                    8 => {
                        let to = u32::from_be_bytes(key) + 150;
                        let range = (Bound::Included(key.to_vec()), Bound::Excluded(to.to_be_bytes().to_vec()));
                        db.delete_range(tree, &range)?;
                    }
                    9 => drop(db.drop_tree(tree)?),
                    10 if tree != other
                        && db.made(At::Writing, tree)?.is_some()
                        && db.made(At::Writing, other)?.is_some() =>
                    {
                        db.swap(tree, other)?;
                    }
                    11 if db.made(At::Writing, tree)?.is_none() => {
                        if let Some(planted) = planted.take() {
                            db.plant(tree, &planted)?;
                        }
                    }
                    12 => match mark.take() {
                        Some(mark) if drawn.once_in(2) => db.rollback(mark)?,
                        Some(mark) => db.release(mark)?,
                        None => mark = Some(db.savepoint()?),
                    },
                    13 if drawn.once_in(6) => drop(db.put(tree, &key, &bytes(1_100_000, 8))?),
                    _ => {}
                }
            }
            Ok(())
        });
        written.unwrap_or_else(|refused| panic!("seed {seed}, write {write}: {refused:?}, {did:?}"));
        // What was not linked is let go of; what was has ended already.
        for lease in leases {
            let _ = hold.end_lease(lease);
        }
        replays(&machine, &mut hold, &format!("seed {seed}, write {write}, {did:?}"));
        if drawn.once_in(5) {
            hold = recovered(&machine, hold, &format!("seed {seed}, recovered after write {write}, {did:?}"));
            if let Some(bound) = bound {
                hold.tree().set_bound(bound);
            }
        }
        if drawn.once_in(6) {
            hold.checkpoint().expect("it is taken");
            replays(&machine, &mut hold, &format!("seed {seed}, a checkpoint after write {write}"));
        }
    }
}

// holds: durable.named-pages-stay
#[test]
fn writes_drawn_that_name_pages_and_let_go_of_them_replay() {
    for seed in 0..60 {
        drawn(seed, 40);
    }
}

#[test]
#[ignore = "takes minutes: the nightly runs it"]
fn many_more_writes_drawn_that_name_pages_replay() {
    for seed in 60..2_000 {
        drawn(seed, 40);
    }
}
