//! How many epochs a database has: a commit's number never has the top bit of its epoch, which says that a page
//! waiting under it is young (young pages, design.md, Reclamation).

use hardwood_format::journal::Kind;
use hardwood_format::seq::Seq;
use hardwood_kernel::commit::{Error, Hold};
use hardwood_kernel::journal::{Journal, LEAST};
use hardwood_sim::machine::Machine;

const WHICH: [u8; 16] = *b"epochs are spent";
const PAGE: u32 = 4096;

/// A database has `1 << 31` epochs: a commit's number never has the top bit of its epoch, which says a page waiting
/// under it is young. The last is made and written in; the one after it, which a recovery has pending, is refused.
// holds: epoch.below-the-young-bit
#[test]
fn an_epoch_of_two_to_the_thirty_one_is_refused() {
    let refused = Hold::make(Machine::new().process(), PAGE, WHICH, LEAST, 1 << 31).map(|_| ());
    assert_eq!(refused, Err(Error::EpochsSpent));
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, (1 << 31) - 1).expect("the last is made");
    hold.transact(|db| db.put(b"t", b"k", b"v").map(|_| ())).expect("it is committed");
    hold.sync().expect("it is synced");
    drop(hold);
    machine.restart(0);
    let mut again = Hold::open(machine.process(), WHICH, LEAST).expect("it recovers");
    let write = again.transact(|db| db.put(b"t", b"k", b"v").map(|_| ())).map(|_| ());
    assert_eq!(write, Err(Error::EpochsSpent));
}

/// A journal with a record of an epoch no database is begun in, whole and with its sums right, is of no file the
/// kernel made: the open that would replay it is refused, and nothing waits under a number with the young bit set
/// (hardwood-performance, in review of young pages).
// holds: epoch.below-the-young-bit
#[test]
fn a_record_of_an_epoch_of_two_to_the_thirty_one_is_refused_where_it_is_read() {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, (1 << 31) - 1).expect("the last is made");
    for n in 0..3u8 {
        hold.transact(|db| db.put(b"t", &[n], &[n; 900]).map(|_| ())).expect("it is committed");
    }
    hold.sync().expect("it is synced");
    drop(hold);
    machine.restart(0);
    // A commit of the epoch after the last, appended after the last commit, of the content it leaves.
    let mut process = machine.process();
    let mut journal = Journal::open(&mut process, WHICH, LEAST).expect("it is found");
    let (mut last, mut content) = (Seq::NONE, None);
    let mut reading = journal.read();
    while let Some((_, record)) = reading.next(&mut process).expect("it is read") {
        if let Kind::Commit { seq, content: of } = record.kind {
            (last, content) = (seq, Some(of));
        }
    }
    let (end, chain) = reading.end();
    journal.at(end, chain);
    let content = content.expect("there is a commit");
    let spent = Kind::Commit { seq: Seq::new(1 << 31, 1), content };
    journal.append(&mut process, spent, 1 << 31, last, &[]).expect("it is appended");
    journal.sync().expect("it is synced");
    drop((journal, process));
    machine.restart(0);
    let opened = Hold::open(machine.process(), WHICH, LEAST).map(|_| ());
    assert_eq!(opened, Err(Error::EpochsSpent));
}
