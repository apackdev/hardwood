//! Values staged under leases and linked into commits, while other commits take and give back space, checkpoints are
//! taken, processes die with what they lease, the power is lost with commits not yet durable, and a recovery has to
//! fall back from a checkpoint that does not verify and replay every commit after the one before.
//!
//! After every step, read from the file: what a live process has filled is as it filled it, every page before the end
//! is the newest commit's, free, held out for a lease, or waiting, and never two of them, and once a lease, a
//! checkpoint or a recovery has ended the leases of the gone, every lease is a live process's. After every recovery,
//! fall backs among them, the rows are those of a commit at least as new as the newest that was durable, and each
//! value that was linked reads as it was filled.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use hardwood_checks::Drawn;
use hardwood_checks::walk::{Said, accounted, chain_pages, pages_under, walk};
use hardwood_format::seq::Seq;
use hardwood_kernel::commit::{Error, Hold, Lease};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::system::{File as _, System as _};
use hardwood_kernel::tree::{self, At};
use hardwood_sim::machine::{Machine, Name, Process};

const WHICH: [u8; 16] = *b"staged, replayed";
const PAGE: u64 = 4096;
const TREE: &[u8] = b"t";
type Rows = BTreeMap<Vec<u8>, Vec<u8>>;

/// A lease and how many of its pages, from the first, are filled with its byte.
struct Filled {
    lease: Lease,
    byte: u8,
    pages: u64,
}

struct Live {
    me: u64,
    hold: Hold<Process>,
    leases: Vec<Filled>,
    /// A recovery expired it: it fills what it leased and lets go of it, and then comes again as another.
    expired: bool,
}

#[derive(Default, Debug, Clone, Copy)]
struct Seen {
    commits: u64,
    links: u64,
    checkpoints: u64,
    died_with: u64,
    ended_for_the_gone: u64,
    power: u64,
    power_unsynced: u64,
    fell_back: u64,
    /// Recoveries made with processes attached, some of which had leases they were filling.
    recovered_attached: u64,
    recovered_under_fills: u64,
    /// Processes a recovery expired with leases they went on filling.
    expired_with: u64,
    /// Values linked that a recovery or a fall back read back as they were filled.
    linked_after_recovery: u64,
    /// Of those, the ones linked after the checkpoint it started from, so that its replay made the link.
    replayed_links: u64,
    /// Values sealed before their last page was written again to end where they do, which the seal refuses.
    refused_seals: u64,
}

impl Seen {
    fn add(self, other: &Seen) -> Seen {
        Seen {
            commits: self.commits + other.commits,
            links: self.links + other.links,
            checkpoints: self.checkpoints + other.checkpoints,
            died_with: self.died_with + other.died_with,
            ended_for_the_gone: self.ended_for_the_gone + other.ended_for_the_gone,
            power: self.power + other.power,
            power_unsynced: self.power_unsynced + other.power_unsynced,
            fell_back: self.fell_back + other.fell_back,
            recovered_attached: self.recovered_attached + other.recovered_attached,
            recovered_under_fills: self.recovered_under_fills + other.recovered_under_fills,
            expired_with: self.expired_with + other.expired_with,
            linked_after_recovery: self.linked_after_recovery + other.linked_after_recovery,
            replayed_links: self.replayed_links + other.replayed_links,
            refused_seals: self.refused_seals + other.refused_seals,
        }
    }
}

struct World {
    machine: Machine,
    at: String,
    live: Vec<Live>,
    rows: Rows,
    /// The rows as each commit since the newest durable one left them, that one first.
    since_durable: Vec<(Seq, Rows)>,
    /// The roots of the two newest checkpoints, the newest last.
    checkpoints: Vec<u64>,
    /// The keys linked since the newest checkpoint, and since the one before, and not put over or deleted since.
    linked_since: [BTreeSet<Vec<u8>>; 2],
    byte: u8,
}

impl World {
    fn open(&mut self) -> &mut Live {
        let process = self.machine.process();
        let me = process.me();
        let hold = Hold::open(process, WHICH, LEAST)
            .unwrap_or_else(|failed| panic!("{}: it does not open: {failed:?}", self.at));
        self.live.push(Live { me, hold, leases: Vec::new(), expired: false });
        self.live.last_mut().expect("it was pushed")
    }

    fn let_go(&self) {
        for (lock, of) in self.machine.held_by_the_dead() {
            self.machine.let_go(lock, of);
        }
    }

    fn rows_of(&mut self, which: usize) -> Rows {
        let at = &self.at;
        let hold = &mut self.live[which].hold;
        hold.catch_up().unwrap_or_else(|failed| panic!("{at}: it does not follow: {failed:?}"));
        let all = (Bound::Unbounded, Bound::Unbounded);
        match hold.tree().scan(At::Newest, TREE, &all, false, usize::MAX) {
            Err(tree::Error::NoSuchTree) => Rows::new(),
            rows => rows.unwrap_or_else(|failed| panic!("{at}: it is not read: {failed:?}")).into_iter().collect(),
        }
    }

    /// A commit was made: its rows are kept until a newer one is durable.
    fn committed(&mut self, seq: Seq) {
        self.since_durable.push((seq, self.rows.clone()));
    }

    fn durable(&mut self, seq: Seq) {
        let newer = self.since_durable.iter().position(|(at, _)| *at > seq).unwrap_or(self.since_durable.len());
        self.since_durable.drain(..newer.saturating_sub(1));
    }

    /// Every lease of a live process is as it was filled, and no two meet.
    fn what_is_filled_is_there(&self) {
        let bytes = self.machine.bytes(Name::Data).expect("there is data");
        let mut extents: Vec<(u64, u64)> = Vec::new();
        for live in &self.live {
            for filled in &live.leases {
                let first = filled.lease.first().get();
                extents.push((first, first + filled.lease.pages()));
                let from = usize::try_from(first * PAGE).expect("it fits");
                let to = from + usize::try_from(filled.pages * PAGE).expect("it fits");
                assert!(
                    bytes.get(from..to).is_some_and(|there| there.iter().all(|byte| *byte == filled.byte)),
                    "{}: what process {} filled from page {first} is written over",
                    self.at,
                    live.me
                );
            }
        }
        extents.sort_unstable();
        assert!(extents.windows(2).all(|two| two[0].1 <= two[1].0), "{}: two leases meet: {extents:?}", self.at);
    }

    /// Every page before the end is the newest commit's, free or held out, or waiting, as the one at `which` says.
    fn accounted_for(&mut self, which: usize) {
        accounted_in(&self.machine, &mut self.live[which].hold, &self.at);
    }

    /// Every lease the lock file holds is a live process's: called once the gone's leases have been ended.
    fn no_lease_of_the_gone(&self, which: usize, seen: &mut Seen) {
        let leases: Vec<(usize, u64, (u64, u64))> = self.live[which].hold.lock_file().leases().collect();
        for (entry, whose, extent) in leases {
            assert!(
                self.machine.is_alive(whose),
                "{}: entry {entry} leases {extent:?} to process {whose}, which is gone",
                self.at
            );
        }
        seen.ended_for_the_gone += 1;
    }

    /// What a recovery found: a commit at least as new as the newest durable, and every linked value as filled.
    fn recovered(&mut self, which: usize, replayed: usize, seen: &mut Seen) {
        let found = self.rows_of(which);
        let Some(at) = self.since_durable.iter().position(|(_, rows)| *rows == found) else {
            panic!(
                "{}: a recovery gave {} rows, which no commit since the newest durable one left",
                self.at,
                found.len()
            );
        };
        seen.linked_after_recovery += found.keys().filter(|key| key.starts_with(b"v")).count() as u64;
        seen.replayed_links += self.linked_since[replayed].iter().filter(|key| found.contains_key(*key)).count() as u64;
        self.linked_since = [BTreeSet::new(), BTreeSet::new()];
        // The commits after it are lost, and what is committed next follows it.
        self.since_durable = vec![(self.since_durable[at].0, found.clone())];
        self.rows = found;
    }

    /// The sessions' processes are told of a recovery: each recovers, or is expired and goes on filling what it leased
    /// until it lets go of it.
    fn attach_again(&mut self, which: usize, seen: &mut Seen) {
        let filling = self.live.iter().any(|live| !live.leases.is_empty());
        // A sync refused may be the recovery's own, which leaves the session poisoned: it is recovered again.
        let mut recovered = self.live[which].hold.recover();
        if recovered == Err(Error::Poisoned) {
            recovered = self.live[which].hold.recover();
        }
        match recovered {
            Ok(_) => {
                seen.recovered_attached += 1;
                seen.recovered_under_fills += u64::from(filling);
                self.no_lease_of_the_gone(which, seen);
            }
            Err(Error::Expired) => {
                self.live[which].expired = true;
                seen.expired_with += u64::from(!self.live[which].leases.is_empty());
            }
            Err(failed) => panic!("{}: a recovery failed: {failed:?}", self.at),
        }
    }

    fn commit(&mut self, which: usize, drawn: &mut Drawn, seen: &mut Seen) {
        let mut changes: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
        for _ in 0..1 + drawn.below(30) {
            // Now and then a value that was linked is deleted or put over, and its pages are given back.
            let key = match drawn.once_in(8) {
                true => format!("v{:02}", drawn.below(40)).into_bytes(),
                false => format!("k{:03}", drawn.below(160)).into_bytes(),
            };
            // Rows of up to most of a page, so that a commit that writes some again frees leaves a page at a time,
            // which a lease of a page may then be given; now and then a value of its own pages.
            let len = if drawn.once_in(10) { 5_000 + drawn.below(30_000) } else { 1 + drawn.below(900) };
            changes.push((key, (!drawn.once_in(4)).then(|| vec![b'a' + drawn.below(26) as u8; len as usize])));
        }
        let done = self.live[which].hold.transact(|db| {
            for (key, value) in &changes {
                match value {
                    Some(value) => drop(db.put(TREE, key, value)?),
                    None => drop(db.delete(TREE, key)?),
                }
            }
            Ok(())
        });
        match done {
            Ok((seq, ())) => {
                seen.commits += 1;
                for (key, value) in changes {
                    for linked in &mut self.linked_since {
                        linked.remove(&key);
                    }
                    match value {
                        Some(value) => drop(self.rows.insert(key, value)),
                        None => drop(self.rows.remove(&key)),
                    }
                }
                self.committed(seq);
            }
            Err(Error::Poisoned | Error::Expired) => self.attach_again(which, seen),
            Err(failed) => panic!("{}: a commit failed: {failed:?}", self.at),
        }
    }

    /// What an expired process does: fill more of what it leased, outside any lock and asking nothing of the session;
    /// let go of one; or, with nothing leased, go, and come again as another.
    fn expired(&mut self, which: usize, drawn: &mut Drawn) {
        let live = &mut self.live[which];
        if live.leases.is_empty() {
            let Live { me, hold, .. } = self.live.remove(which);
            drop(hold);
            self.machine.kill(me);
            self.let_go();
            self.open();
            return;
        }
        let one = drawn.below(live.leases.len() as u64) as usize;
        let left = live.leases[one].lease.pages() - live.leases[one].pages;
        if left > 0 && !drawn.once_in(3) {
            let filled = &mut live.leases[one];
            let more = 1 + drawn.below(left);
            let bytes = vec![filled.byte; usize::try_from(more * PAGE).expect("it fits")];
            live.hold
                .fill(&filled.lease, filled.pages, &bytes)
                .unwrap_or_else(|failed| panic!("{}: an expired fill failed: {failed:?}", self.at));
            filled.pages += more;
        } else {
            let filled = live.leases.swap_remove(one);
            live.hold.end_lease(filled.lease).unwrap_or_else(|failed| panic!("{}: {failed:?}", self.at));
        }
    }

    /// A lease filled to its end is sealed and linked under a key of its own.
    fn link(&mut self, which: usize, drawn: &mut Drawn, seen: &mut Seen) {
        let live = &mut self.live[which];
        if live.leases.is_empty() {
            return;
        }
        let one = drawn.below(live.leases.len() as u64) as usize;
        let filled = &mut live.leases[one];
        // What is left of it is filled first.
        let left = filled.lease.pages() - filled.pages;
        if left > 0 {
            let bytes = vec![filled.byte; usize::try_from(left * PAGE).expect("it fits")];
            live.hold
                .fill(&filled.lease, filled.pages, &bytes)
                .unwrap_or_else(|failed| panic!("{}: a fill failed: {failed:?}", self.at));
            filled.pages += left;
        }
        // The value ends inside its last page, which is written again to end there: the rest of it is zeros, as a
        // value's last page is (`format::leaf::Spill`).
        // Longer than a cell holds, which a value of one page that ends early may not be.
        let len = filled.pages * PAGE - drawn.below(PAGE - 1_100);
        // Now and then it is sealed first as it was filled, its last page not zero past its end (no fill is of
        // zeros), and the seal refuses it.
        if !len.is_multiple_of(PAGE) && drawn.once_in(4) {
            match live.hold.sealed(&filled.lease, len) {
                Err(Error::Tree(tree::Error::NotTheTree(hardwood_format::Malformed::Reserved))) => {
                    seen.refused_seals += 1
                }
                Err(Error::Poisoned | Error::Expired) => return self.attach_again(which, seen),
                sealed => {
                    panic!("{}: a value whose last page is not zero past its end was sealed: {sealed:?}", self.at)
                }
            }
        }
        let last = vec![filled.byte; usize::try_from(len - (filled.pages - 1) * PAGE).expect("it fits")];
        live.hold
            .fill(&filled.lease, filled.pages - 1, &last)
            .unwrap_or_else(|failed| panic!("{}: {failed:?}", self.at));
        filled.pages -= 1;
        let sealed = match live.hold.sealed(&filled.lease, len) {
            Ok(sealed) => sealed,
            Err(Error::Poisoned | Error::Expired) => return self.attach_again(which, seen),
            Err(failed) => panic!("{}: {failed:?}", self.at),
        };
        let key = format!("v{:02}", drawn.below(40)).into_bytes();
        match live.hold.transact(|db| db.link(TREE, &key, sealed)) {
            Ok((seq, _)) => {
                let filled = live.leases.swap_remove(one);
                for linked in &mut self.linked_since {
                    linked.insert(key.clone());
                }
                self.rows.insert(key, vec![filled.byte; usize::try_from(len).expect("it fits")]);
                self.committed(seq);
                seen.links += 1;
            }
            Err(Error::Poisoned | Error::Expired) => self.attach_again(which, seen),
            Err(failed) => panic!("{}: a link failed: {failed:?}", self.at),
        }
    }

    /// Every process goes, with what it leases; the power is lost or it is not, and a sync made everything durable
    /// first or it did not. A process opens the database and recovers it.
    fn all_go(&mut self, which: usize, drawn: &mut Drawn, seen: &mut Seen) {
        let synced = drawn.once_in(2);
        if synced {
            match self.live[which].hold.sync() {
                Ok(seq) => self.durable(seq),
                Err(_) => return self.attach_again(which, seen),
            }
        }
        let power = !synced || drawn.once_in(2);
        for Live { me, hold, leases, .. } in std::mem::take(&mut self.live) {
            if !power {
                self.machine.kill(me);
            }
            drop((hold, leases));
        }
        if power {
            self.machine.restart(drawn.number());
            seen.power += 1;
            seen.power_unsynced += u64::from(!synced);
        } else {
            self.let_go();
        }
        self.checkpoints.clear();
        self.open();
        self.no_lease_of_the_gone(0, seen);
        self.recovered(0, 0, seen);
        self.after_recovery(0, seen);
    }

    /// Every process goes having made everything durable, and what the newest checkpoint's sync left is not to be
    /// believed: its root is written over. A recovery falls back to the one before and replays every commit after it.
    fn fall_back(&mut self, which: usize, seen: &mut Seen) {
        let [before, newest] = self.checkpoints[..] else { return };
        if before == newest {
            return;
        }
        match self.live[which].hold.sync() {
            Ok(seq) => self.durable(seq),
            Err(_) => return self.attach_again(which, seen),
        }
        for Live { me, hold, leases, .. } in std::mem::take(&mut self.live) {
            drop((hold, leases));
            self.machine.kill(me);
        }
        self.let_go();
        let mut lies = self.machine.process();
        let mut data = lies.data().expect("there is data");
        data.write(newest * PAGE + 64, &[0x5A; 32]).expect("it is written");
        data.sync().expect("it is synced");
        let number = lies.me();
        drop((data, lies));
        self.machine.kill(number);
        self.let_go();
        self.checkpoints.clear();
        self.open();
        seen.fell_back += 1;
        self.no_lease_of_the_gone(0, seen);
        self.recovered(0, 1, seen);
        self.after_recovery(0, seen);
    }

    /// The recovered session is synced, so that what it holds is where a loss of power comes back to. A sync refused
    /// before may come to this one, and the session is recovered from that as from any.
    fn after_recovery(&mut self, which: usize, seen: &mut Seen) {
        for _ in 0..3 {
            match self.live[which].hold.sync() {
                Ok(seq) => return self.durable(seq),
                Err(Error::Poisoned) => self.attach_again(which, seen),
                Err(failed) => panic!("{}: {failed:?}", self.at),
            }
        }
        panic!("{}: the recovered session is never synced", self.at);
    }
}

/// Every page before the end is the newest commit's, free or held out, or waiting, as `hold` says: nothing if it is
/// told of a recovery as it follows.
fn accounted_in(machine: &Machine, hold: &mut Hold<Process>, at: &str) {
    if hold.catch_up().is_err() {
        return;
    }
    let file = machine.bytes(Name::Data).expect("there is data");
    let lock = hold.lock_file();
    let words = lock.words(lock.state().in_use);
    let newest = walk(&file, words.catalog).unwrap_or_else(|failed| panic!("{at}: {failed}"));
    let db = hold.tree();
    let space =
        words.space.map(|spill| chain_pages(&file, spill, PAGE).unwrap_or_else(|failed| panic!("{at}: {failed}")));
    let space = space.unwrap_or_default();
    let mut said = Said { end: db.store().end(), free: db.space().free_and_out(), waiting: BTreeSet::new(), space };
    for (_, (first, pages)) in db.space().queued() {
        said.waiting.extend(first..first + pages);
    }
    for (_, child, level) in db.dropped().collect::<Vec<_>>() {
        said.waiting.extend(pages_under(&file, &child, level).unwrap_or_else(|failed| panic!("{at}: {failed}")));
    }
    accounted(&newest, &[], &said).unwrap_or_else(|failed| panic!("{at}: {failed}"));
}

fn run(seed: u64, steps: u64) -> Seen {
    let mut seen = Seen::default();
    let seen = &mut seen;
    let mut drawn = Drawn::new(seed);
    let machine = Machine::new();
    machine.draw_from(seed);
    let mut world = World {
        machine,
        at: format!("seed {seed}"),
        live: Vec::new(),
        rows: Rows::new(),
        since_durable: vec![(Seq::NONE, Rows::new())],
        checkpoints: Vec::new(),
        linked_since: [BTreeSet::new(), BTreeSet::new()],
        byte: 0,
    };
    let maker = world.machine.process();
    let me = maker.me();
    let hold = Hold::make(maker, 4096, WHICH, LEAST, 1).expect("it is made");
    world.live.push(Live { me, hold, leases: Vec::new(), expired: false });
    for step in 0..steps {
        world.at = format!("seed {seed}, step {step}");
        if world.live.is_empty() {
            world.open();
        }
        let which = drawn.below(world.live.len() as u64) as usize;
        if world.live[which].expired {
            world.expired(which, &mut drawn);
            world.what_is_filled_is_there();
            continue;
        }
        match drawn.below(41) {
            0..=9 => world.commit(which, &mut drawn, seen),
            10..=12 => match world.live[which].hold.checkpoint() {
                Ok(taken) => {
                    world.no_lease_of_the_gone(which, seen);
                    if taken.is_some() {
                        seen.checkpoints += 1;
                        let root = world.live[which].hold.lock_file().root().map_or(0, |(page, _)| page.get());
                        world.checkpoints.push(root);
                        world.linked_since = [BTreeSet::new(), std::mem::take(&mut world.linked_since[0])];
                        if world.checkpoints.len() > 2 {
                            world.checkpoints.remove(0);
                        }
                    }
                }
                Err(Error::Poisoned | Error::Expired) => world.attach_again(which, seen),
                Err(failed) => panic!("{}: a checkpoint failed: {failed:?}", world.at),
            },
            13..=18 => match world.live[which].hold.lease(if drawn.once_in(2) { 1 } else { 1 + drawn.below(12) }) {
                Ok(lease) => {
                    world.no_lease_of_the_gone(which, seen);
                    world.byte = world.byte % 250 + 1;
                    let byte = world.byte;
                    world.live[which].leases.push(Filled { lease, byte, pages: 0 });
                }
                Err(Error::NoLease) => {}
                Err(Error::Poisoned | Error::Expired) => world.attach_again(which, seen),
                Err(failed) => panic!("{}: a lease failed: {failed:?}", world.at),
            },
            // It fills some more of one, outside any lock.
            19..=25 if !world.live[which].leases.is_empty() => {
                let live = &mut world.live[which];
                let one = drawn.below(live.leases.len() as u64) as usize;
                let filled = &mut live.leases[one];
                let left = filled.lease.pages() - filled.pages;
                if left > 0 {
                    let more = 1 + drawn.below(left);
                    let bytes = vec![filled.byte; usize::try_from(more * PAGE).expect("it fits")];
                    live.hold
                        .fill(&filled.lease, filled.pages, &bytes)
                        .unwrap_or_else(|failed| panic!("{}: a fill failed: {failed:?}", world.at));
                    filled.pages += more;
                }
                if drawn.once_in(3) {
                    live.hold.sync_fills().unwrap_or_else(|failed| panic!("{}: {failed:?}", world.at));
                }
            }
            26..=30 => world.link(which, &mut drawn, seen),
            31 if !world.live[which].leases.is_empty() => {
                let live = &mut world.live[which];
                let filled = live.leases.swap_remove(drawn.below(live.leases.len() as u64) as usize);
                live.hold.end_lease(filled.lease).unwrap_or_else(|failed| panic!("{}: {failed:?}", world.at));
            }
            32..=33 if world.live.len() < 4 => drop(world.open()),
            // One dies, with what it leases.
            34..=35 if world.live.len() > 1 => {
                let Live { me, hold, leases, .. } = world.live.remove(which);
                seen.died_with += u64::from(!leases.is_empty());
                world.machine.kill(me);
                drop((hold, leases));
                world.let_go();
            }
            36 => match world.live[which].hold.sync() {
                Ok(seq) => world.durable(seq),
                Err(Error::Poisoned | Error::Expired) => world.attach_again(which, seen),
                Err(failed) => panic!("{}: a sync failed: {failed:?}", world.at),
            },
            // A sync is refused after a commit, and the session is recovered with every process there: the commits
            // not yet durable are appended again and replayed, and the extents being filled are spared.
            39 => {
                world.commit(which, &mut drawn, seen);
                let Some(live) = world.live.get_mut(which) else { continue };
                let name = Name::Segment(live.hold.journal().tail().segment);
                if !world.machine.names().contains(&name) {
                    continue;
                }
                world.machine.refuse_next_sync(name);
                match live.hold.sync() {
                    Ok(seq) => world.durable(seq),
                    Err(Error::Poisoned | Error::Expired) => world.attach_again(which, seen),
                    Err(failed) => panic!("{}: a sync failed: {failed:?}", world.at),
                }
            }
            37 => world.all_go(which, &mut drawn, seen),
            38 => world.fall_back(which, seen),
            _ => match world.live[which].hold.catch_up() {
                Ok(_) => {
                    let found = world.rows_of(which);
                    assert!(found == world.rows, "{}: {} rows of {}", world.at, found.len(), world.rows.len());
                }
                Err(Error::Poisoned | Error::Expired) => world.attach_again(which, seen),
                Err(failed) => panic!("{}: {failed:?}", world.at),
            },
        }
        world.what_is_filled_is_there();
        if !world.live.is_empty() {
            world.accounted_for(0);
        }
    }
    std::mem::take(seen)
}

// holds: replay.spares-staged-extents
#[test]
fn replay_gives_no_commit_a_staged_extent_and_reads_what_was_linked_there_falling_back_or_not() {
    // Each seed on a thread of its own: they share nothing.
    let each: Vec<Seen> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..40).map(|seed| scope.spawn(move || run(seed, 300))).collect();
        runs.into_iter().map(|run| run.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    let seen = each.iter().fold(Seen::default(), |all, one| all.add(one));
    eprintln!("{seen:?}");
    assert!(seen.links > 300 && seen.died_with > 30 && seen.checkpoints > 200, "{seen:?}");
    assert!(seen.power_unsynced > 30 && seen.fell_back > 30 && seen.linked_after_recovery > 300, "{seen:?}");
    assert!(seen.replayed_links > 100 && seen.recovered_under_fills > 30 && seen.expired_with > 30, "{seen:?}");
    assert!(seen.refused_seals > 30, "{seen:?}");
}

/// Before any checkpoint: a value is linked and made durable, then put over in a commit that is not, and the commit
/// after it takes pages. The power goes, and a crash may keep the put over it or lose it. A recovery replays from the
/// empty database: the value reads as it was filled, or the put over it was kept. With nothing held before the first
/// checkpoint the commit after the one that stopped using the value was given its extent, and a crash that lost the
/// put over it left the link replayed naming that commit's pages: every other seed read `NotTheTree(Reserved)`.
// holds: replay.spares-staged-extents
#[test]
fn a_value_freed_by_a_commit_not_yet_durable_is_not_written_over_before_any_checkpoint() {
    let value = |n: u8| (0..40_000_u32).map(|at| (at % 241) as u8 ^ n.wrapping_mul(29)).collect::<Vec<u8>>();
    let put = |hold: &mut Hold<Process>, key: &[u8], bytes: &[u8]| {
        hold.transact(|db| db.put(TREE, key, bytes).map(|_| ())).expect("it is committed");
    };
    let staged = |hold: &mut Hold<Process>, n: u8| {
        let lease = hold.lease(40_000_u64.div_ceil(PAGE)).expect("it is leased");
        hold.fill(&lease, 0, &value(n)).expect("it is filled");
        hold.sealed(&lease, 40_000).expect("it is sealed")
    };
    for seed in 0..16 {
        let machine = Machine::new();
        let mut one = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
        put(&mut one, b"a", &[1; 10]);
        let spill = staged(&mut one, 1);
        one.transact(|db| db.link(TREE, b"k", spill).map(|_| ())).expect("it is linked");
        one.sync().expect("it is made durable");
        put(&mut one, b"k", b"short");
        put(&mut one, b"b", &[2; 10]);
        let other = staged(&mut one, 2);
        assert!(other.page != spill.page, "seed {seed}: the extent is leased again");
        drop(one);
        machine.restart(seed);
        let mut opened = Hold::open(machine.process(), WHICH, LEAST).expect("it is recovered");
        let got = opened.tree().get(At::Newest, TREE, b"k").expect("it is read").expect("it is there");
        assert!(got == value(1) || got == b"short", "seed {seed}: {} bytes", got.len());
    }
}

/// A fall back, and a crash after it: the recovery holds what the session that fell back held. A value linked before
/// the first of two checkpoints is put over, so once the second is published the session gives its extent out again,
/// to a value linked after it. A third checkpoint lies, and the open falls back to the second, which stands alone: held
/// before itself, the first commit after the put over is let go, and the replayed link takes its extent. The session
/// writes, and the power goes before it takes another. The next recovery stands on the second too, and holds it alone
/// as the epoch record says: held back to the empty database, as a record saying nothing is held before it would have
/// it, what the put over freed would wait while the replayed link reached it.
// holds: replay.spares-staged-extents
#[test]
fn a_link_replayed_after_a_fall_back_and_a_crash_is_given_what_the_session_that_fell_back_gave_out() {
    // The first twice as long as the second: the commits after the first is let go take pages of it (young pages),
    // and the second is still given what is left of it.
    let len = |n: u8| if n == 1 { 80_000_u64 } else { 40_000 };
    let value = |n: u8| (0..len(n)).map(|at| (at % 241) as u8 ^ n.wrapping_mul(29)).collect::<Vec<u8>>();
    let put = |hold: &mut Hold<Process>, key: &[u8], bytes: &[u8]| {
        hold.transact(|db| db.put(TREE, key, bytes).map(|_| ())).expect("it is committed");
    };
    let staged = |hold: &mut Hold<Process>, n: u8| {
        let lease = hold.lease(len(n).div_ceil(PAGE)).expect("it is leased");
        hold.fill(&lease, 0, &value(n)).expect("it is filled");
        hold.sealed(&lease, len(n)).expect("it is sealed")
    };
    let machine = Machine::new();
    let mut one = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    put(&mut one, b"a", &[1; 10]);
    let first = staged(&mut one, 1);
    one.transact(|db| db.link(TREE, b"j", first).map(|_| ())).expect("it is linked");
    put(&mut one, b"j", b"short");
    let before = one.checkpoint().expect("it is taken").expect("there is something newer");
    put(&mut one, b"b", &[2; 10]);
    let second = one.checkpoint().expect("it is taken").expect("there is something newer");
    assert_eq!(one.lock_file().checkpoints(), (second, before));
    put(&mut one, b"c", &[3; 10]);
    let again = staged(&mut one, 2);
    let (at, was) = (again.page.get(), first.page.get());
    assert!(at < was + len(1).div_ceil(PAGE) && was < at + len(2).div_ceil(PAGE), "given out again: {at} and {was}");
    one.transact(|db| db.link(TREE, b"k", again).map(|_| ())).expect("it is linked");
    put(&mut one, b"d", &[4; 10]);
    one.checkpoint().expect("it is taken").expect("there is something newer");
    let lied = one.lock_file().root().map(|(page, _)| page.get()).expect("there is a tree");
    put(&mut one, b"e", &[5; 10]);
    one.sync().expect("it is made durable");
    drop(one);
    machine.restart(0);
    let mut liar = machine.process();
    let mut data = liar.data().expect("there is data");
    data.write(lied * PAGE + 64, &[0x5A; 32]).expect("it is written");
    data.sync().expect("it is synced");
    drop((data, liar));
    let mut opened = Hold::open(machine.process(), WHICH, LEAST).expect("it falls back");
    assert_eq!(opened.lock_file().checkpoints(), (second, second), "it stands alone");
    accounted_in(&machine, &mut opened, "fallen back");
    put(&mut opened, b"f", &[6; 10]);
    opened.sync().expect("it is made durable");
    drop(opened);
    machine.restart(0);
    let mut opened = Hold::open(machine.process(), WHICH, LEAST).expect("it is recovered");
    assert_eq!(opened.lock_file().checkpoints(), (second, second), "it stands alone still");
    accounted_in(&machine, &mut opened, "recovered after the fall back");
    let got = opened.tree().get(At::Newest, TREE, b"k").expect("it is read").expect("it is there");
    assert!(got == value(2), "{} bytes", got.len());
}
