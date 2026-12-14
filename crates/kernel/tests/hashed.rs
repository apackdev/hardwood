//! How much a value too long for a cell is hashed, counted in the blocks the hash's compression function is given
//! (`docs/track.md`, W34). The count is the program's, every thread's together, so this is one test alone in its
//! program, and a build with checks, which is the build that keeps the count.

#![cfg(debug_assertions)]

use hardwood_format::hash::{Blake3, blocks_compressed};
use hardwood_kernel::commit::Hold;
use hardwood_kernel::journal::LEAST;
use hardwood_sim::machine::Machine;

const WHICH: [u8; 16] = *b"a database's own";
const PAGE: u32 = 4096;
/// Sixteen chunks of the hash: bytes of this many more are as many blocks more wherever they begin in what is
/// hashed, a block for each 64 bytes and one for each chunk joined to what is before it.
const LEN: usize = 16 << 10;

fn blocks(work: impl FnOnce()) -> usize {
    let before = blocks_compressed();
    work();
    blocks_compressed() - before
}

/// The blocks hashed by a put of `len` bytes under a key and its commit, in a database of its own whose tree is
/// there already.
fn put_and_committed(len: usize) -> usize {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| db.put(b"t", b"a row before", &[1; 8]).map(drop)).expect("it is committed");
    let value = vec![7; len];
    blocks(|| {
        hold.transact(|db| db.put(b"t", b"k", &value).map(drop)).expect("it is committed");
    })
}

/// A value too long for a cell is hashed once where it is put, and the commit that writes its pages says that hash
/// of them and takes none. The journal's record of the put is hashed with it too, as every record is, which is the
/// one other time: so bytes of `LEN` more are two of them hashed more, and not three.
#[test]
fn a_long_value_put_is_hashed_once_and_its_record_once() {
    let unit = blocks(|| _ = Blake3::of(&vec![7; 2 * LEN])) - blocks(|| _ = Blake3::of(&vec![7; LEN]));
    assert_eq!(unit, LEN / 64 + LEN / 1024, "a block for each 64 bytes, and one for each chunk joined");
    let more = put_and_committed(2 * LEN) - put_and_committed(LEN);
    assert_eq!(more, 2 * unit, "{more} blocks more for {LEN} bytes more, which hashed once is {unit}");
}
