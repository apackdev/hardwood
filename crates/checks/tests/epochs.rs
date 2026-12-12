//! How many epochs a database has: a commit's number never has the top bit of its epoch, which says that a page
//! waiting under it is young (young pages, design.md, Reclamation).

use hardwood_kernel::commit::{Error, Hold};
use hardwood_kernel::journal::LEAST;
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
