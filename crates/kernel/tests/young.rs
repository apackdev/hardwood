//! Young pages (`models/young.rs`, design.md, Reclamation): a page born after every checkpoint held waits for the
//! readers, the roots kept and the newest commit alone, and not for the checkpoint before the newest. It waits under
//! the commit that stopped using it with the top bit of that number set, and the noted word holds a commit a
//! checkpoint is being taken of.

use std::sync::{Arc, Mutex};

use hardwood_format::seq::Seq;
use hardwood_kernel::commit::{Error, Hold};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::space::YOUNG;
use hardwood_kernel::system::{File, System};
use hardwood_kernel::tree::At;
use hardwood_sim::machine::{Machine, Process};
use hardwood_sim::schedule::{self, Deaths, Ended, Part};

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;

fn made(epoch: u32) -> (Machine, Hold<Process>) {
    let machine = Machine::new();
    let hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, epoch).expect("it is made");
    (machine, hold)
}

/// Every row of the tree written again, so that every page of it is: what the commit before wrote it stops using.
fn rewrite<S: System>(hold: &mut Hold<S>, n: u8) -> Seq {
    let (seq, ()) = hold
        .transact(|db| (0..60u8).try_for_each(|key| db.put(b"t", &[key], &[n; 300]).map(|_| ())))
        .expect("it is committed");
    seq
}

/// Two checkpoints published, so that a checkpoint is before the newest and pages written since are young.
fn settled(hold: &mut Hold<Process>) {
    for n in 0..2 {
        rewrite(hold, n);
        hold.checkpoint().expect("it is taken");
    }
}

fn key(seq: Seq) -> u64 {
    u64::from_le_bytes(seq.to_bytes())
}

/// What waits young, by the commit that stopped using it.
fn young(hold: &mut Hold<Process>) -> Vec<(u64, (u64, u64))> {
    hold.tree()
        .space()
        .queued()
        .filter(|(commit, _)| commit & YOUNG != 0)
        .map(|(at, extent)| (at & !YOUNG, extent))
        .collect()
}

/// With nothing reading, what a commit stops using of pages born after the newest checkpoint is young, and the next
/// commit is given it: the file does not grow between checkpoints, where it grew by every page each commit wrote.
#[test]
fn a_page_born_since_the_newest_checkpoint_is_given_out_again_at_the_next_commit() {
    let (_machine, mut hold) = made(1);
    settled(&mut hold);
    rewrite(&mut hold, 2);
    let second = rewrite(&mut hold, 3);
    let waiting = young(&mut hold);
    assert!(!waiting.is_empty() && waiting.iter().all(|(at, _)| *at == key(second)), "{waiting:?}");
    let third = rewrite(&mut hold, 4);
    let waiting = young(&mut hold);
    assert!(waiting.iter().all(|(at, _)| *at == key(third)), "what the second let go is free: {waiting:?}");
    let end = hold.tree().store().end();
    for n in 0..40 {
        rewrite(&mut hold, 5 + n);
    }
    assert!(hold.tree().store().end() <= end + 2, "{} pages from {end}", hold.tree().store().end());
}

/// A reader holds what it reads: young pages a commit stops using while it reads wait until it ends, and are given
/// out at the commit after.
#[test]
fn a_reader_holds_the_young_pages_it_reads() {
    let (_machine, mut hold) = made(1);
    settled(&mut hold);
    rewrite(&mut hold, 2);
    let reader = hold.read().expect("it reads");
    let second = rewrite(&mut hold, 3);
    for n in 0..4 {
        rewrite(&mut hold, 4 + n);
    }
    assert!(young(&mut hold).iter().any(|(at, _)| *at == key(second)), "held while the reader reads");
    drop(reader);
    rewrite(&mut hold, 9);
    assert!(young(&mut hold).iter().all(|(at, _)| *at > key(second)), "free once it is done");
}

/// The commit a checkpoint is being taken of, noted in the lock file by a checkpointer that syncs outside the writer
/// lock, is held: what a commit after it stops using of its pages is not young, and waits for the checkpoints.
#[test]
fn a_commit_noted_for_a_checkpoint_keeps_its_pages_from_being_young() {
    let (_machine, mut hold) = made(1);
    settled(&mut hold);
    let noted = rewrite(&mut hold, 2);
    hold.lock_file().raise_noted(noted);
    let after = rewrite(&mut hold, 3);
    assert!(young(&mut hold).iter().all(|(at, _)| *at != key(after)), "nothing of the noted commit is young");
    assert!(hold.tree().space().queued().any(|(at, _)| at == key(after)), "it waits for the checkpoints");
    // A publish of another, older, leaves it; its own clears it.
    hold.lock_file().clear_noted(after);
    assert_eq!(hold.lock_file().noted_word(), noted);
    hold.lock_file().clear_noted(noted);
    let next = rewrite(&mut hold, 4);
    assert!(young(&mut hold).iter().any(|(at, _)| *at == key(next)), "young again once it is cleared");
}

/// What waits young is freed by no checkpoint, and is not counted among the pages that force one.
#[test]
fn young_pages_force_no_checkpoint() {
    let (_machine, mut hold) = made(1);
    settled(&mut hold);
    rewrite(&mut hold, 2);
    let reader = hold.read().expect("it reads");
    for n in 0..20 {
        rewrite(&mut hold, 3 + n);
    }
    let waiting: u64 = young(&mut hold).iter().map(|(_, (_, pages))| pages).sum();
    assert!(waiting > 20, "{waiting} pages wait young");
    let counted: u64 =
        hold.tree().space().queued().filter(|(at, _)| at & YOUNG == 0).map(|(_, (_, pages))| pages).sum();
    assert_eq!(hold.tree().waiting(None), counted);
    drop(reader);
}

/// A database has `1 << 31` epochs: a commit's number never has the top bit of its epoch, which says a page waiting
/// under it is young. The last is made and written in; the one after it, which a recovery has pending, is refused.
#[test]
fn an_epoch_of_two_to_the_thirty_one_is_refused() {
    let machine = Machine::new();
    let refused = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1 << 31).map(|_| ());
    assert_eq!(refused, Err(Error::EpochsSpent));
    let (machine, mut hold) = made((1 << 31) - 1);
    rewrite(&mut hold, 1);
    hold.sync().expect("it is synced");
    drop(hold);
    machine.restart(0);
    let mut again = Hold::open(machine.process(), WHICH, LEAST).expect("it recovers");
    let write = again.transact(|db| db.put(b"t", b"k", b"v").map(|_| ())).map(|_| ());
    assert_eq!(write, Err(Error::EpochsSpent));
}

/// A checkpointer in another process notes its commit and syncs its tree outside the writer lock, while a writer
/// rewrites every row, commit after commit. The pages of the noted commit, born after the newest checkpoint, are held by
/// the noted word: none is given out while the checkpointer syncs, and a recovery after a power loss that can stand on
/// nothing older than what it published, the one before written over, reads it whole.
#[test]
fn a_checkpoint_being_taken_in_another_process_holds_the_tree_it_syncs() {
    let mut reached = 0;
    for seed in 0..48 {
        let (machine, mut hold) = made(1);
        settled(&mut hold);
        let before = hold.lock_file().root().expect("a root").0.get();
        rewrite(&mut hold, 2);
        drop(hold);
        let commits = Arc::new(Mutex::new(Vec::new()));
        let taken = Arc::new(Mutex::new(None));
        let writer: Part = Box::new({
            let commits = Arc::clone(&commits);
            move |process: &mut Process| {
                let mut hold = Hold::join(process, WHICH, LEAST, 1).expect("it joins");
                for n in 0..8 {
                    let seq = rewrite(&mut hold, 3 + n);
                    commits.lock().expect("one at a time").push((seq, hold.lock_file().checkpoints().0));
                }
                hold.sync().expect("it is synced");
            }
        });
        let checkpointer: Part = Box::new({
            let taken = Arc::clone(&taken);
            move |process: &mut Process| {
                let mut hold = Hold::join(process, WHICH, LEAST, 1).expect("it joins");
                *taken.lock().expect("one at a time") = hold.checkpoint().expect("it is taken");
            }
        });
        let outcome = schedule::run(&machine, seed, Deaths::None, vec![writer, checkpointer]);
        assert!(outcome.ended.values().all(|ended| *ended == Ended::Finished), "seed {seed}: {:?}", outcome.ended);
        // Two commits or more after the one taken, made before it was published: the first stops using its pages,
        // the second is given what the first let go.
        if let Some(taken) = *taken.lock().expect("it is done") {
            reached += u32::from(
                commits
                    .lock()
                    .expect("it is done")
                    .iter()
                    .filter(|(seq, newest)| *seq > taken && *newest < taken)
                    .count()
                    >= 2,
            );
        }
        // The checkpoint before the one published is written over, so a recovery stands on what was published or on
        // nothing.
        let mut lies = machine.process();
        let mut data = lies.data().expect("there is data");
        data.write(before * u64::from(PAGE) + 64, &[0x5A; 32]).expect("it is written");
        data.sync().expect("it is synced");
        machine.kill(lies.me());
        machine.restart(seed);
        let mut again = Hold::open(machine.process(), WHICH, LEAST).expect("it stands on what was published");
        again.catch_up().expect("it follows");
        for key in 0..60u8 {
            let value = again.tree().get(At::Newest, b"t", &[key]).expect("it is read");
            assert_eq!(value.as_deref(), Some(&[10; 300][..]), "seed {seed}, row {key}");
        }
    }
    assert!(reached > 8, "{reached} seeds of two commits or more while a checkpoint was being taken");
}

/// A root kept reads what it read as it was kept: the young pages commits after it stop using wait for it, are not
/// given out while it is kept, and are given out once it is let go.
#[test]
fn a_root_kept_holds_the_young_pages_it_reads() {
    let (_machine, mut hold) = made(1);
    settled(&mut hold);
    let kept_at = rewrite(&mut hold, 2);
    let kept = hold.tree().hold();
    for n in 0..6 {
        rewrite(&mut hold, 3 + n);
    }
    for key in 0..60u8 {
        let value = hold.tree().get(At::Held(kept), b"t", &[key]).expect("it is read");
        assert_eq!(value.as_deref(), Some(&[2; 300][..]), "row {key}");
    }
    let after = young(&mut hold).into_iter().filter(|(at, _)| *at > key(kept_at)).map(|(at, _)| at).min();
    hold.tree().let_go(kept).expect("it is let go");
    rewrite(&mut hold, 9);
    rewrite(&mut hold, 10);
    let left = after.expect("something waits young for it");
    assert!(young(&mut hold).iter().all(|(at, _)| *at > left), "free once it is let go");
}
