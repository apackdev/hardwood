//! When a page written since the newest checkpoint may be given out again: as soon as no reader holds it, where
//! today it waits for two checkpoints.
//!
//! A page is in commit `h`'s tree exactly when the commit that wrote it is at or before `h` and the commit that
//! stopped using it is after `h`. So the whole rule of `docs/design.md`, Reclamation, is that a page may be given
//! out again once no holder names a commit in that stretch: no reader, no checkpoint a recovery may start from, no
//! checkpoint being taken, and the newest commit. Today's rule asks more, that the commit which stopped using it is
//! at or before the checkpoint before the newest, and so every page written between two checkpoints is a page of
//! its own: in the reply appended to, about 41,500 of them a checkpoint, each written back by its sync and each
//! counted among the pages waiting that force the next one.
//!
//! A page whose stamp is after every checkpoint held is in no checkpoint's tree, and is young: it waits for the
//! readers and the newest commit alone. What the writer knows is the stamp, and the lock file's words, which it
//! looks at once as it commits, under the writer lock. The stamp is when the page was born for every page but a
//! planted one, which shares it with the pages of the commit newest as its load began. Two things make that not
//! enough, and each is a field of [`Protocol`] whose test shows it is needed:
//!
//! - **A checkpoint being taken.** A checkpointer notes its commit under the writer lock and syncs the data file
//!   outside it, so a writer in another process commits meanwhile. A page of the noted commit, stamped after the
//!   newest checkpoint and stopped using by such a commit, is young by the stamp alone, and is given out and
//!   written over while the checkpointer syncs the tree it is to publish. Today nothing has to: until a checkpoint is
//!   published before the newest every commit is held (#428), and after that today's rule holds every later one by
//!   waiting for two. Two may be taken at once, by checkpointers in two processes, and the kernel has one word: a
//!   publish clears it only where it is its own, and a note only raises it, or the first published lets go of what
//!   the second is syncing.
//! - **A plant.** A planted tree's pages are stamped with the commit that was newest as its load began, and the
//!   plant's record in the journal names them until the journal is trimmed past it. One stopped using after the
//!   newest checkpoint and stamped after it is young by the stamp, and given out, a replay of the plant reads it
//!   written over. The kernel holds it by the same word: the commit that plants raises it to itself, so no page of
//!   the plant is young until a checkpoint at or after the plant is published. A link's extents are values, which
//!   keep today's rule, and are not modelled.
//!
//! The word is cleared by a checkpointer only where it holds its own commit and what is published is at or past it.
//! A checkpointer finds it has nothing to publish where another was published since its note, and that one may be
//! older than its own commit, while the word holds a plant made since the older one was noted: cleared there, the
//! plant is young under a checkpoint before it (hardwood-performance, in review of the code).
//!
//! The model: a tree of one page, which every commit writes again in a slot of the file that is free and stops
//! using where it was, as the reply appended to writes its index's leaves again at every flush; slots enough for
//! a page to be given out again; a reader; one or two checkpointers, each in a process of its own, which may die and
//! be followed by another; and a load that a commit plants. A commit is one step, as it is one turn at the writer lock: it looks
//! at the holders, makes free what waited, takes its slot and queues the page it stopped using.
//!
//! What it asks: that no page is written over while anything holds it. What holds a page is judged from what is so
//! and not from what the writer knows: the commit that wrote it, which for a planted page is after its stamp, and
//! every holder there is, a checkpointer that would publish among them.
//!
//! What it leaves out: how a reader starts and how its lease runs out (`reclaim`), which the rule here does not
//! change, a reader being one more holder; a retained root, which is a reader here: the kernel's look takes the
//! roots it keeps apart from the floor (`reclaim_before`'s `held`), and the young bound has to take them too; the free-extent tree; values; a tree of more than one page, whose pages
//! each go as this one does; and how a page's being young is said. Here it is part of what waits, which every
//! process and every recovery sees. The kernel has to say it with the waiting entry in the space's chain: kept in
//! one process's memory, a recovery that builds the space from its checkpoint's chain has the page waiting, and a
//! link replayed claims it while it waits (`staged.rs`, failed by the first trial of the rule, #427).
//!
//! Nor is a writer in another process that follows the commits since its own, since the rule leaves it holding
//! nothing and what it reads safe. It reads the newest commit's tree, which the newest holds, and the space's chain
//! from the newest page back to the page stamped with its own commit (`docs/design.md`, Space). A page of the chain
//! in use is never freed; the chain before is freed only by a commit that begins it again, as a whole from nothing,
//! and a follow back from after that commit stops at its first page and reads the whole, never reaching a page the
//! chain before had. Every page the follow reads is held to the place, checksum and stamp the page after it names,
//! so a page given out again would be refused and not believed. What the code owes: a follower last at a commit
//! before one that begins the chain again, whose chain before has been given out young and written over, follows
//! and builds the space the newest commit said.

use crate::explore::{Parted, Whole};

/// The rules, one field each. [`Protocol::DESIGN`] is all seven; [`Protocol::MASTER`] is the kernel as it is, and
/// [`Protocol::BEFORE`] the kernel before its first rule.
#[derive(Clone, Copy, Debug)]
pub struct Protocol {
    /// Before any checkpoint every commit is held: the empty database is what a recovery replays from, every record
    /// after it, and a plant among them names its pages.
    pub every_commit_is_held_before_a_checkpoint: bool,
    /// And until a checkpoint is published before the newest: the first trims nothing, and a recovery whose one
    /// checkpoint does not verify replays from the empty database the same.
    pub the_empty_database_is_held_until_the_second: bool,
    /// A page stamped after every checkpoint held, and after the one being taken, waits for the readers and the
    /// newest commit alone, not for the checkpoint before the newest.
    pub young_pages_wait_for_readers_alone: bool,
    /// The commit a checkpoint is being taken of is held by a word of the lock file, for every checkpoint and not
    /// only the first, until a checkpoint is published.
    pub every_noted_commit_is_held: bool,
    /// The commit that plants raises the noted word to itself: a page of the plant is young only once a checkpoint at
    /// or after it is published.
    pub a_plant_raises_the_noted_word: bool,
    /// A publish clears the noted word only where it holds its own commit, and a note only raises it: of two being
    /// taken at once, the first published leaves the second's held.
    pub a_publish_clears_only_its_own_note: bool,
    /// A checkpointer that has nothing to publish, another published since its note, clears its note only where what
    /// is published is at or past its commit.
    pub nothing_to_publish_clears_only_what_is_published: bool,
}

impl Protocol {
    /// All seven.
    pub const DESIGN: Protocol = Protocol {
        every_commit_is_held_before_a_checkpoint: true,
        the_empty_database_is_held_until_the_second: true,
        young_pages_wait_for_readers_alone: true,
        every_noted_commit_is_held: true,
        a_plant_raises_the_noted_word: true,
        a_publish_clears_only_its_own_note: true,
        nothing_to_publish_clears_only_what_is_published: true,
    };

    /// The kernel as it is: every page waits for the checkpoint before the newest, or with none before it for ever,
    /// and no word holds a commit being checkpointed.
    pub const MASTER: Protocol = Protocol {
        every_commit_is_held_before_a_checkpoint: true,
        the_empty_database_is_held_until_the_second: true,
        young_pages_wait_for_readers_alone: false,
        every_noted_commit_is_held: false,
        a_plant_raises_the_noted_word: false,
        a_publish_clears_only_its_own_note: false,
        nothing_to_publish_clears_only_what_is_published: false,
    };

    /// The kernel before it held anything with no checkpoint: the newest held with none before it, and the first
    /// checkpoint's commit by a word as it was taken.
    pub const BEFORE: Protocol = Protocol {
        every_commit_is_held_before_a_checkpoint: false,
        the_empty_database_is_held_until_the_second: false,
        ..Protocol::MASTER
    };
}

/// How many slots the file has for the tree's page.
const SLOTS: usize = 3;

/// How many readers there are.
const READERS: usize = 1;

/// The tree, its holders, and how much may happen to them.
#[derive(Clone, Copy, Debug)]
pub struct Young {
    /// The rules in force.
    pub protocol: Protocol,
    /// Commits in the run, plants among them.
    pub commits: u8,
    /// Checkpoints noted in the run.
    pub checkpoints: u8,
    /// Checkpointers that may take one at once, one or two.
    pub checkpointers: usize,
    /// Checkpointers that die.
    pub deaths: u8,
    /// Loads begun, each planted by a commit.
    pub plants: u8,
}

/// A page in a slot: the commit it is stamped with, the commit that wrote it, and the commit that stopped using it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Page {
    stamp: u8,
    written: u8,
    stopped: Option<u8>,
}

/// A page waiting to be given out again: its slot, the commit that stopped using it, and whether it is young.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Waiting {
    slot: usize,
    stopped: u8,
    young: bool,
}

/// Where the checkpointer is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Checkpointer {
    Idle,
    /// It noted the commit under the writer lock, and is syncing the data file outside it; and the newest checkpoint
    /// as it noted.
    Noted(u8, Option<u8>),
    /// The sync returned, and it is to publish.
    Synced(u8, Option<u8>),
}

/// What the system holds.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct System {
    /// What each slot holds, if it was ever written: a slot given out again keeps its page until it is written over.
    slots: [Option<Page>; SLOTS],
    /// Whether each slot is free to be given out.
    free: [bool; SLOTS],
    /// What waits.
    waiting: Vec<Waiting>,
    /// The newest commit, and the slot its tree's page is in.
    newest: u8,
    root: usize,
    /// The lock file's words: the newest checkpoint, the one before it, and the commit noted by a checkpoint being
    /// taken.
    checkpoint: Option<u8>,
    previous: Option<u8>,
    noted: Option<u8>,
    readers: [Option<u8>; READERS],
    /// Each checkpointer: one that is not in the run stays idle.
    checkpointer: [Checkpointer; 2],
    /// The commit newest as a load began, if one is under way.
    load: Option<u8>,
    /// The plants' records still in the journal: the commit, and the slot and stamp of the page it names.
    records: Vec<(u8, usize, u8)>,
}

/// What the checks keep.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Ghost {
    /// A page was written over while something held it.
    written_over: bool,
    /// A young page was given out again while a checkpoint stood: the rule did something today's would not.
    young_given: bool,
    /// A planted page waited, stamped after the newest checkpoint.
    planted_waited: bool,
}

/// How much of what [`Young`] allows has happened.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Spent {
    commits: u8,
    checkpoints: u8,
    deaths: u8,
    plants: u8,
}

/// Everything that tells one moment from another.
pub type State = Whole<System, Ghost, Spent>;

/// One thing that can happen. The number is a slot, or a reader.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    /// A commit writes the tree again into a free slot.
    Commit(usize),
    /// A commit plants the load into a free slot.
    Plant(usize),
    /// A load begins.
    Load,
    /// A reader takes the newest commit.
    Read(usize),
    /// It is done.
    Done(usize),
    /// A checkpointer notes the newest commit, under the writer lock.
    Note(usize),
    /// Its sync of the data file returns.
    Synced(usize),
    /// It publishes, under the writer lock, and the journal is trimmed.
    Publish(usize),
    /// It dies, and another process will take the next.
    Die(usize),
}

impl Young {
    /// What the commit about to be made finds free, once it has made free what waited: by the readers and the
    /// newest for a young page, and by the checkpoint held too for any other.
    fn released(&self, system: &System) -> System {
        let mut system = system.clone();
        let readers = system.readers.iter().flatten().copied().min();
        let held = if self.protocol.the_empty_database_is_held_until_the_second {
            Some(system.previous.unwrap_or(0))
        } else {
            system.previous.or(system.checkpoint).or(if self.protocol.every_commit_is_held_before_a_checkpoint {
                Some(0)
            } else {
                system.noted
            })
        };
        let old = [readers, held, Some(system.newest)].into_iter().flatten().min().unwrap_or(system.newest);
        let young = [readers, Some(system.newest)].into_iter().flatten().min().unwrap_or(system.newest);
        let mut kept = Vec::new();
        for entry in system.waiting.drain(..) {
            if entry.stopped <= if entry.young { young } else { old } {
                system.free[entry.slot] = true;
            } else {
                kept.push(entry);
            }
        }
        system.waiting = kept;
        system
    }

    /// Whether the page that stops being used is young, by what the writer knows: its stamp and the lock file.
    fn young(&self, system: &System, page: &Page) -> bool {
        if !self.protocol.young_pages_wait_for_readers_alone {
            return false;
        }
        // Before any checkpoint the empty database is what a recovery starts from, and every page is born after it.
        let empty = self.protocol.every_commit_is_held_before_a_checkpoint.then_some(0);
        let Some(after) = system.checkpoint.max(system.noted).or(empty) else { return false };
        page.stamp > after
    }

    /// The commits that hold a page whose stretch they are in: what is so, not what the writer knows.
    fn holders(system: &System) -> Vec<u8> {
        let mut holders: Vec<u8> = system.readers.iter().flatten().copied().collect();
        holders.extend(system.checkpoint);
        holders.extend(system.previous);
        holders.push(system.newest);
        // A checkpointer that would publish what it noted: one of an older commit than the newest checkpoint says
        // nothing new and publishes nothing.
        for checkpointer in system.checkpointer {
            if let Checkpointer::Noted(at, _) | Checkpointer::Synced(at, _) = checkpointer
                && system.checkpoint.is_none_or(|newest| at > newest)
            {
                holders.push(at);
            }
        }
        holders
    }

    /// Whether anything holds the page in a slot.
    fn held(system: &System, slot: usize) -> bool {
        let Some(page) = system.slots[slot] else { return false };
        let in_tree = |at: u8| page.written <= at && page.stopped.is_none_or(|stopped| at < stopped);
        // A record holds what it names while a recovery may replay it: after the oldest checkpoint it may start
        // from, the one before the newest or, with none before it, the empty database, since the first trims nothing
        // and a recovery whose one checkpoint does not verify replays every record.
        let replayed = |seq: u8| system.previous.is_none_or(|from| seq > from);
        Self::holders(system).into_iter().any(in_tree)
            || system.records.iter().any(|(seq, at, stamp)| replayed(*seq) && *at == slot && *stamp == page.stamp)
    }
}

impl Parted for Young {
    type System = System;
    type Ghost = Ghost;
    type Spent = Spent;
    type Action = Action;

    fn initial(&self) -> Vec<State> {
        let mut slots = [None; SLOTS];
        slots[0] = Some(Page { stamp: 0, written: 0, stopped: None });
        let mut free = [true; SLOTS];
        free[0] = false;
        let system = System {
            slots,
            free,
            waiting: Vec::new(),
            newest: 0,
            root: 0,
            checkpoint: None,
            previous: None,
            noted: None,
            readers: [None; READERS],
            checkpointer: [Checkpointer::Idle; 2],
            load: None,
            records: Vec::new(),
        };
        vec![Whole { system, ghost: Ghost::default(), spent: Spent::default() }]
    }

    fn actions(&self, system: &System, spent: &Spent) -> Vec<Action> {
        let mut actions = Vec::new();
        if spent.commits < self.commits {
            let released = self.released(system);
            for slot in (0..SLOTS).filter(|slot| released.free[*slot]) {
                actions.push(Action::Commit(slot));
                if system.load.is_some() {
                    actions.push(Action::Plant(slot));
                }
            }
        }
        if system.load.is_none() && spent.plants < self.plants {
            actions.push(Action::Load);
        }
        for (at, reader) in system.readers.iter().enumerate() {
            actions.push(if reader.is_some() { Action::Done(at) } else { Action::Read(at) });
        }
        for (at, checkpointer) in system.checkpointer.iter().enumerate().take(self.checkpointers) {
            match checkpointer {
                Checkpointer::Idle if spent.checkpoints < self.checkpoints => actions.push(Action::Note(at)),
                Checkpointer::Idle => {}
                Checkpointer::Noted(..) => actions.push(Action::Synced(at)),
                Checkpointer::Synced(..) => actions.push(Action::Publish(at)),
            }
            if *checkpointer != Checkpointer::Idle && spent.deaths < self.deaths {
                actions.push(Action::Die(at));
            }
        }
        actions
    }

    fn step(&self, system: &System, action: &Action) -> System {
        match *action {
            Action::Commit(slot) | Action::Plant(slot) => {
                let mut system = self.released(system);
                let seq = system.newest + 1;
                let stamp = match action {
                    Action::Plant(_) => system.load.take().expect("a load is under way"),
                    _ => seq,
                };
                let root = system.root;
                let mut page = system.slots[root].expect("the tree has a page");
                page.stopped = Some(seq);
                let young = self.young(&system, &page);
                system.slots[root] = Some(page);
                system.waiting.push(Waiting { slot: root, stopped: seq, young });
                system.slots[slot] = Some(Page { stamp, written: seq, stopped: None });
                system.free[slot] = false;
                system.newest = seq;
                system.root = slot;
                if let Action::Plant(_) = action {
                    system.records.push((seq, slot, stamp));
                    if self.protocol.a_plant_raises_the_noted_word {
                        system.noted = system.noted.max(Some(seq));
                    }
                }
                system
            }
            Action::Load => System { load: Some(system.newest), ..system.clone() },
            Action::Read(at) => {
                let mut system = system.clone();
                system.readers[at] = Some(system.newest);
                system
            }
            Action::Done(at) => {
                let mut system = system.clone();
                system.readers[at] = None;
                system
            }
            Action::Note(by) => {
                let mut system = system.clone();
                system.checkpointer[by] = Checkpointer::Noted(system.newest, system.checkpoint);
                // Before the rule of the second, the first checkpoint's commit was held by a word as it was taken.
                let first = !self.protocol.the_empty_database_is_held_until_the_second && system.checkpoint.is_none();
                if self.protocol.every_noted_commit_is_held || first {
                    system.noted = system.noted.max(Some(system.newest));
                }
                system
            }
            Action::Synced(by) => {
                let Checkpointer::Noted(at, before) = system.checkpointer[by] else { unreachable!("it noted") };
                let mut system = system.clone();
                system.checkpointer[by] = Checkpointer::Synced(at, before);
                system
            }
            Action::Publish(by) => {
                let Checkpointer::Synced(at, before) = system.checkpointer[by] else { unreachable!("it synced") };
                let mut system = system.clone();
                system.checkpointer[by] = Checkpointer::Idle;
                let own = system.noted == Some(at);
                // Another published since its note: it has nothing to publish, as the kernel finds, the one published
                // perhaps older than its own.
                if system.checkpoint != before {
                    let past = system.checkpoint.is_some_and(|newest| newest >= at);
                    if own && (past || !self.protocol.nothing_to_publish_clears_only_what_is_published) {
                        system.noted = None;
                    }
                } else if system.checkpoint.is_none_or(|newest| at > newest) {
                    system.previous = system.checkpoint;
                    system.checkpoint = Some(at);
                    if own || !self.protocol.a_publish_clears_only_its_own_note {
                        system.noted = None;
                    }
                    // The journal is kept from the commit of the checkpoint before the newest.
                    let previous = system.previous;
                    system.records.retain(|(seq, _, _)| previous.is_none_or(|kept| *seq > kept));
                } else if own && self.protocol.a_publish_clears_only_its_own_note {
                    system.noted = None;
                }
                system
            }
            // The noted word stays: nobody can tell a checkpointer that died from one still syncing, and a process
            // that died clears nothing. Clearing it would be safe, since a checkpointer that died publishes nothing,
            // so no test asks for it: it is what the kernel can do, and it keeps young pages waiting until a
            // checkpoint noted after it is published.
            Action::Die(by) => {
                let mut system = system.clone();
                system.checkpointer[by] = Checkpointer::Idle;
                system
            }
        }
    }

    fn note(&self, ghost: &Ghost, before: &System, action: &Action, after: &System) -> Ghost {
        let mut ghost = *ghost;
        if let Action::Commit(slot) | Action::Plant(slot) = *action {
            // Judged as the commit takes the slot: after it made free what waited, before it wrote.
            let released = self.released(before);
            if Self::held(&released, slot) {
                ghost.written_over = true;
            }
            let given = before.waiting.iter().any(|entry| entry.young && !released.waiting.contains(entry));
            if given && before.checkpoint.is_some() {
                ghost.young_given = true;
            }
            let planted = after.waiting.last().is_some_and(|entry| {
                let page = after.slots[entry.slot].expect("what waits was written");
                page.stamp < page.written && before.checkpoint.is_some_and(|newest| page.stamp > newest)
            });
            if planted {
                ghost.planted_waited = true;
            }
        }
        ghost
    }

    fn spend(&self, spent: &Spent, action: &Action) -> Spent {
        let mut spent = *spent;
        match action {
            Action::Commit(_) => spent.commits += 1,
            Action::Plant(_) => spent.commits += 1,
            Action::Load => spent.plants += 1,
            Action::Note(_) => spent.checkpoints += 1,
            Action::Die(_) => spent.deaths += 1,
            _ => {}
        }
        spent
    }
}

/// What must hold, and what must be reached for the rest to mean anything.
pub mod holds {
    use super::State;

    /// No page is written over while a reader, a checkpoint, a checkpoint being taken, the newest commit or a
    /// record of the journal holds it.
    pub fn no_page_is_written_over_while_held(state: &State) -> bool {
        !state.ghost.written_over
    }

    /// A young page was given out again while a checkpoint stood.
    pub fn a_young_page_is_given_out(state: &State) -> bool {
        state.ghost.young_given
    }

    /// A planted page, stamped after the newest checkpoint, came to wait.
    pub fn a_planted_page_waits(state: &State) -> bool {
        state.ghost.planted_waited
    }
}

#[cfg(test)]
mod tests {
    use super::{Protocol, Young, holds};
    use crate::explore::{Check, Finding};

    const RUN: Young =
        Young { protocol: Protocol::DESIGN, commits: 6, checkpoints: 3, checkpointers: 1, deaths: 1, plants: 1 };

    /// Two checkpointers taking one each at once.
    const TWO: Young = Young { checkpointers: 2, checkpoints: 2, deaths: 0, plants: 0, ..RUN };

    fn safety(model: &Young) -> Check<'_, Young> {
        Check::new(model)
            .may_end(|_| true)
            .limit(8_000_000)
            .always("no page is written over while held", holds::no_page_is_written_over_while_held)
    }

    // holds: reclaim.young-waits-for-readers-alone
    #[test]
    fn a_young_page_is_given_out_again_and_nothing_held_is_written_over() {
        let report = safety(&RUN)
            .sometimes("a young page is given out while a checkpoint stands", holds::a_young_page_is_given_out)
            .sometimes("a planted page waits", holds::a_planted_page_waits)
            .run();
        report.assert_holds();
        eprintln!("young: design: {} states, depth {}", report.states, report.depth);
    }

    /// The kernel as it is: nothing young is given out again, so in three slots no plant comes after a checkpoint with a
    /// slot free for it, and only that nothing held is written over is asked.
    #[test]
    fn the_kernel_as_it_is_writes_nothing_held_over() {
        let report = safety(&Young { protocol: Protocol::MASTER, ..RUN }).run();
        report.assert_holds();
        eprintln!("young: master: {} states, depth {}", report.states, report.depth);
    }

    /// With nothing held before the first checkpoint, a planted page stopped using by the commit after the plant is
    /// written over by the one after that, under the plant's record, which a recovery replays from the empty
    /// database (`staged.rs`, `a_value_freed_by_a_commit_not_yet_durable_is_not_written_over_before_any_checkpoint`).
    #[test]
    fn with_nothing_held_before_a_checkpoint_a_planted_page_is_written_over_under_its_record() {
        let report = safety(&Young { protocol: Protocol::BEFORE, ..RUN }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken before the hold, in {} steps", trace.steps.len());
    }

    /// With only the first checkpoint's commit held by a word, a writer in another process stops using a page of
    /// the commit being checkpointed, finds it young by its stamp, and writes over it before the checkpoint is
    /// published.
    #[test]
    fn without_every_noted_commit_held_a_checkpoint_being_taken_is_written_over() {
        let protocol = Protocol { every_noted_commit_is_held: false, ..Protocol::DESIGN };
        let report = safety(&Young { protocol, plants: 0, ..RUN }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken without the noted word, in {} steps", trace.steps.len());
    }

    /// A planted page is stamped before the commit that plants it, and is young by its stamp once stopped using:
    /// given out again, it is written over under the plant's record.
    #[test]
    fn without_the_plant_s_note_a_planted_page_is_written_over_under_its_record() {
        let protocol = Protocol { a_plant_raises_the_noted_word: false, ..Protocol::DESIGN };
        let report = safety(&Young { protocol, deaths: 0, ..RUN }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken without the plant's note, in {} steps", trace.steps.len());
    }

    /// Two checkpointers and a plant (hardwood-performance's input, in review of the code): one notes a commit, a
    /// plant raises the word past it, the other notes the plant and syncs, the first publishes, and the second finds
    /// it has nothing to publish. Cleared by the second, the word no longer holds the plant, whose page is young under
    /// the first's checkpoint, and given out under the plant's record.
    #[test]
    fn a_checkpointer_with_nothing_to_publish_that_clears_its_note_lets_a_plant_be_written_over() {
        let protocol = Protocol { nothing_to_publish_clears_only_what_is_published: false, ..Protocol::DESIGN };
        let report = safety(&Young { protocol, plants: 1, ..TWO }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken by a note cleared with nothing to publish, in {} steps", trace.steps.len());
    }

    /// The same with the guard: two checkpointers and a plant hold.
    // holds: reclaim.young-waits-for-readers-alone
    #[test]
    fn two_checkpointers_and_a_plant_hold() {
        let report = safety(&Young { plants: 1, ..TWO }).run();
        report.assert_holds();
        eprintln!("young: two at once and a plant: {} states, depth {}", report.states, report.depth);
    }

    /// Two checkpointers at once: one takes the commit before, the other a later one, and every young page waits
    /// for what either would publish.
    // holds: reclaim.young-waits-for-readers-alone
    #[test]
    fn two_checkpoints_taken_at_once_hold_what_each_would_publish() {
        let report = safety(&TWO)
            .sometimes("a young page is given out while a checkpoint stands", holds::a_young_page_is_given_out)
            .run();
        report.assert_holds();
        eprintln!("young: two at once: {} states, depth {}", report.states, report.depth);
    }

    /// With the word cleared by whichever publishes: one notes a commit, the other a later one, and the first
    /// publishes; a commit stops using a page of the second's tree, young by its stamp with no word, and the next
    /// writes over it before the second is published.
    #[test]
    fn a_publish_that_clears_another_s_note_lets_its_checkpoint_be_written_over() {
        let protocol = Protocol { a_publish_clears_only_its_own_note: false, ..Protocol::DESIGN };
        let report = safety(&Young { protocol, ..TWO }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken by another's publish, in {} steps", trace.steps.len());
    }

    /// With the empty database held only before the first checkpoint: a load is planted, the commit after stops
    /// using its page, the first checkpoint is published of that commit, and the next commit writes over the planted
    /// page under its record, which a recovery whose one checkpoint does not verify replays from the empty database
    /// (`plants.rs`, `a_planted_tree_put_over_before_the_first_checkpoint_is_replayed_from_the_empty_database`).
    #[test]
    fn with_the_empty_database_held_only_before_the_first_a_planted_page_is_written_over_under_its_record() {
        let protocol = Protocol { the_empty_database_is_held_until_the_second: false, ..Protocol::DESIGN };
        let report = safety(&Young { protocol, deaths: 0, ..RUN }).run();
        let Finding::Broken { property, trace } = &report.finding else { panic!("{report}") };
        assert_eq!(*property, "no page is written over while held");
        eprintln!("young: broken held only before the first, in {} steps", trace.steps.len());
    }
}
