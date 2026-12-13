//! The order a row of a reading is run in on the two stores it is of.
//!
//! Two stores timed commit by commit in one process, on one disk, are not timed apart: what one has written and
//! left for the system to write back, and its checkpoints, fall in the other's time. LMDB's reply made durable at
//! every flush took 77 to 100 s beside the door and 21 to 26 s with the door loaded and doing nothing
//! (`docs/track.md`, W16). So a row is run in passes, each one store's alone, with both at rest before it.

use std::time::Duration;

/// One of the two stores a reading is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    /// LMDB, under elmdb v2's lowering.
    Lmdb,
    /// The door.
    Door,
}

/// Two stores that are asked the same things, each of which can be brought to rest.
pub trait Pair<T> {
    /// How either fails.
    type Error;

    /// Run `what` on `on` and say how long it took.
    ///
    /// # Errors
    /// Whatever the store refused.
    fn run(&mut self, on: Store, what: &T) -> Result<Duration, Self::Error>;

    /// Bring both to rest, off the clock: nothing either has written is left for the system to write back.
    ///
    /// # Errors
    /// Whatever the sync failed with.
    fn rest(&mut self) -> Result<(), Self::Error>;
}

/// What each store took for the things of a row that were kept, in the order they were run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    /// On LMDB.
    pub lmdb: Vec<Duration>,
    /// On the door.
    pub door: Vec<Duration>,
}

/// Run a row: its first half whole on LMDB and then whole on the door, its second on the door and then on LMDB, so
/// that neither is always the one that follows the other, with both brought to rest before each of the four
/// passes. The first `settling` things of each pass are run and not kept. Each store is asked every thing once, in
/// the order the halves give them.
///
/// # Errors
/// The first failure of the pair, at which nothing more is asked of it.
pub fn alone<T, P: Pair<T>>(pair: &mut P, halves: [&[T]; 2], settling: usize) -> Result<Row, P::Error> {
    let mut row = Row::default();
    for (half, on) in [(0, Store::Lmdb), (0, Store::Door), (1, Store::Door), (1, Store::Lmdb)] {
        pair.rest()?;
        // SCRATCH, never merged: each pass's own median.
        let mut pass = Vec::new();
        for (at, what) in halves[half].iter().enumerate() {
            let took = pair.run(on, what)?;
            if at >= settling {
                pass.push(took);
                match on {
                    Store::Lmdb => row.lmdb.push(took),
                    Store::Door => row.door.push(took),
                }
            }
        }
        pass.sort_unstable();
        eprintln!("ROW pass: {on:?} half {half}: median {:?} of {}", pass.get(pass.len() / 2), pass.len());
    }
    Ok(row)
}
