//! Which pages of the file hold nothing anyone can read, and which will once nobody holds what they were.
//!
//! **Free extents.** A run of free pages is one extent, whatever freed its pages and in whatever order: giving
//! pages back joins them to the free pages on either side. Extents are found by where they are, to be joined,
//! and by how long they are, so that the smallest that holds a run is found without looking at the others.
//!
//! **The queue.** A page a commit stops using is still what the commit before it reads, and every commit before
//! that back to the one that wrote it. So it waits, under the number of the commit that stopped using it, and is
//! free once nothing holds a commit before that one. That is the whole rule: [`Space::release`] is told the oldest
//! commit anything holds.
//!
//! **Young pages.** A page born after every checkpoint held is in no checkpoint's tree, and no recovery reads it: it
//! waits for the readers and the newest commit alone, not for the checkpoint before the newest (`models/young.rs`).
//! Such pages wait under the commit that stopped using them with [`YOUNG`] set in its number, so that they sort after
//! every other and what a commit says of the space says it: [`Space::release`] never reaches them, and
//! [`Space::release_young`] makes them free.
//!
//! **What changed.** A commit says what it changed of the space since the commit before, and what changed is kept as
//! it changes: each extent that came to be free or stopped being, and each that came to wait or stopped. An extent
//! that comes and then goes, or goes and then comes, is no change. Reading what changed is as long as what changed,
//! whatever the space is.
//!
//! **Going back.** A commit refused leaves the space as it found it: from a mark, each change is kept with what undoes
//! it, and going back undoes them, the newest first.
//!
//! Nothing here reads the file or knows what a page is. What is free is kept in memory: the file has no place
//! that says it until there is a checkpoint to say it in, which is a later stage's.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

/// Pages one after another: the first, and how many.
pub type Extent = (u64, u64);

/// The bit of the number a page waits under that says it is young: the top bit of the epoch, which no epoch has, the
/// kernel refusing one of `1 << 31` and after.
pub const YOUNG: u64 = 1 << 63;

/// The free pages of a file and the pages waiting to be.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Space {
    /// Each free extent, by its first page. No two touch.
    free: BTreeMap<u64, u64>,
    /// The same extents by how long they are.
    sizes: BTreeSet<(u64, u64)>,
    /// What each commit stopped using.
    queued: BTreeMap<u64, Vec<Extent>>,
    /// How many pages wait under each commit.
    queued_pages: BTreeMap<u64, u64>,
    /// How many of those wait under a commit and not young: their sum, kept as they wait and stop waiting.
    waiting_old: u64,
    /// What is leased, and the parts of it that are free: held out, and given to nothing meanwhile. What a commit
    /// says is free is what is free and what is held out, the pages of both in runs, and is kept nowhere: a run is
    /// found from an extent of either where it lies ([`Space::said_of`], W46).
    leased: Vec<Extent>,
    out: Vec<Extent>,
    /// What changed since the space was last said.
    changed: Changed,
    /// Since a mark, each change and what undoes it.
    undo: Option<Undo>,
    /// Room for the changes since the next mark: that of the mark before, with nothing in it (W46).
    room: Vec<Step>,
    /// How many extents it has looked at, in a build with checks: [`Space::looked`].
    looked: Looked,
    /// Of those, how many it looked at to make free what waited: [`Space::released`].
    released: Looked,
}

/// A count of the extents a space has looked at: each one an operation reads of its free extents, of those held out,
/// of those a commit says are free, or of those waiting, whether it then changes it or not. It is not what the space
/// is, so two spaces alike but for it are alike.
#[derive(Clone, Default, Debug)]
struct Looked(#[cfg(debug_assertions)] core::cell::Cell<u64>);

impl PartialEq for Looked {
    fn eq(&self, _: &Looked) -> bool {
        true
    }
}

impl Eq for Looked {}

/// What changed of the space since it was last said: what stopped being free and what came to be, and what stopped
/// waiting and what came to.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Changed {
    /// Free extents that were said and are not now.
    pub free_out: BTreeSet<Extent>,
    /// Free extents that are now and were not said.
    pub free_in: BTreeSet<Extent>,
    /// What was said to wait and does not now.
    pub waiting_out: BTreeSet<(u64, Extent)>,
    /// What waits now and was not said to.
    pub waiting_in: BTreeSet<(u64, Extent)>,
}

/// A change since a mark, as what undoes it is found from it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// A free extent came to be.
    Freed(Extent),
    /// A free extent stopped being.
    Unfreed(Extent),
    /// An extent came to be free as a commit says it.
    Told(Extent),
    /// An extent stopped being free as a commit says it.
    Untold(Extent),
    /// An extent came to wait under a commit, at the end of what waits under it.
    Queued(u64),
    /// Everything that waited under a commit stopped waiting.
    Released(u64, Vec<Extent>),
    /// The space was said: what changed before. Kept elsewhere, so that a change is no longer for it: it is four
    /// ordered sets, and the others are an extent.
    Said(Box<Changed>),
}

/// The most changes room is kept for from one mark to the next.
const ROOM: usize = 4096;

/// What undoes the changes since a mark: each change, and what was leased and held out at the mark.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Undo {
    steps: Vec<Step>,
    leased: Vec<Extent>,
    out: Vec<Extent>,
}

/// Extents joined where one ends and the next begins, in the order they lie in: the same pages in as few runs as they
/// lie in. A commit stops using pages that were mostly written together, and each extent that waits is said in the
/// space's chain and given back on its own. The extents share no page; an empty one is left out.
#[must_use]
pub fn joined(mut extents: Vec<Extent>) -> Vec<Extent> {
    extents.retain(|(_, pages)| *pages > 0);
    extents.sort_unstable();
    let mut runs: Vec<Extent> = Vec::with_capacity(extents.len());
    for (first, pages) in extents {
        match runs.last_mut() {
            Some((at, held)) if *at + *held == first => *held += pages,
            last => {
                debug_assert!(last.is_none_or(|(at, held)| *at + *held < first), "extents joined share no page");
                runs.push((first, pages));
            }
        }
    }
    runs
}

/// Whether two extents share a page: one that only touches the other shares none.
fn overlap((at, held): Extent, (first, pages): Extent) -> bool {
    at < first + pages && first < at + held
}

impl Space {
    /// A file with nothing free and nothing waiting.
    #[must_use]
    pub fn new() -> Space {
        Space::default()
    }

    /// That `extents` more were looked at.
    #[allow(clippy::unused_self, reason = "a build with checks counts them")]
    fn look(&self, extents: u64) {
        #[cfg(debug_assertions)]
        self.looked.0.set(self.looked.0.get() + extents);
        let _ = extents;
    }

    /// How many extents it has looked at since it was made: each one an operation read of what is free, held out, said
    /// to be free or waiting. Counted in a build with checks, for `cost.run-by-what-it-changed`.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn looked(&self) -> u64 {
        self.looked.0.get()
    }

    /// Of what [`Space::looked`] counts, the extents it made free that waited, each once, as the oldest commit held
    /// passes the commit that stopped using it: what a commit looks at for what commits before it stopped using.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn released(&self) -> u64 {
        self.released.0.get()
    }

    /// Carry on the counts of what `before` looked at, as a space built in its place.
    pub fn counted_as(&mut self, before: &Space) {
        self.looked = before.looked.clone();
        self.released = before.released.clone();
    }

    /// What `check` answers, what it looks at not counted: a check's reading of the space is not an operation's.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn unlooked<T>(&self, check: impl FnOnce() -> T) -> T {
        let looked = self.looked.0.get();
        let answer = check();
        self.looked.0.set(looked);
        answer
    }

    fn step(&mut self, step: Step) {
        if let Some(undo) = &mut self.undo {
            undo.steps.push(step);
        }
    }

    fn insert(&mut self, first: u64, pages: u64) {
        self.free.insert(first, pages);
        self.sizes.insert((pages, first));
        self.step(Step::Freed((first, pages)));
    }

    fn remove(&mut self, first: u64, pages: u64) {
        self.free.remove(&first);
        self.sizes.remove(&(pages, first));
        self.step(Step::Unfreed((first, pages)));
    }

    /// Whether what a commit says is free is kept apart from what is free: whether anything is leased.
    fn apart(&self) -> bool {
        !self.leased.is_empty()
    }

    /// The extent free as a commit says it that `(at, held)` is of, itself free or held out: the run of pages free
    /// or held out that it lies in (W46). It is the extent, with what is free or held out against either end of it,
    /// and against that in its turn. With nothing held out it is the extent itself, no two free extents touching.
    ///
    /// Each look is at the few extents held out and at the free one on either side.
    fn said_of(&self, (mut at, mut held): Extent) -> Extent {
        if self.out.is_empty() {
            return (at, held);
        }
        loop {
            self.look(self.out.len() as u64 + 2);
            let end = at + held;
            let before = self.out.iter().copied().find(|&(first, pages)| first + pages == at).or_else(|| {
                let (&first, &pages) = self.free.range(..at).next_back()?;
                (first + pages == at).then_some((first, pages))
            });
            let after = self.out.iter().find(|&&(first, _)| first == end).map(|&(_, pages)| pages);
            let after = after.or_else(|| self.free.get(&end).copied());
            if before.is_none() && after.is_none() {
                return (at, held);
            }
            if let Some((first, pages)) = before {
                (at, held) = (first, held + pages);
            }
            held += after.unwrap_or(0);
        }
    }

    /// Whether something free or held out ends where `page` begins: an extent that begins at `page` is then not the
    /// beginning of a run.
    fn touched_before(&self, page: u64) -> bool {
        self.look(self.out.len() as u64 + 1);
        self.out.iter().any(|&(first, pages)| first + pages == page)
            || self.free.range(..page).next_back().is_some_and(|(&first, &pages)| first + pages == page)
    }

    /// An extent is free as a commit says it, or stops being: what was said of it is what changed, undone.
    fn tell(&mut self, extent: Extent, free: bool) {
        let (to, from) = if free {
            (&mut self.changed.free_in, &mut self.changed.free_out)
        } else {
            (&mut self.changed.free_out, &mut self.changed.free_in)
        };
        if !from.remove(&extent) {
            to.insert(extent);
        }
        self.step(if free { Step::Told(extent) } else { Step::Untold(extent) });
    }

    /// Pages are free as a commit says it, which were not: `said` is the run they are now of, and what of it is
    /// before them and after them was free as a commit says it, each an extent.
    fn tell_joined(&mut self, (first, pages): Extent, (at, held): Extent) {
        if at < first {
            self.tell((at, first - at), false);
        }
        if first + pages < at + held {
            self.tell((first + pages, at + held - first - pages), false);
        }
        self.tell((at, held), true);
    }

    /// Pages are no longer free as a commit says it, which were of the extent `within`, free as a commit says it.
    fn tell_cut(&mut self, (first, pages): Extent, (at, held): Extent) {
        debug_assert!(at <= first && first + pages <= at + held, "pages {first}..{} were not all free", first + pages);
        self.tell((at, held), false);
        if at < first {
            self.tell((at, first - at), true);
        }
        if first + pages < at + held {
            self.tell((first + pages, at + held - first - pages), true);
        }
    }

    /// Make pages free, joined to the free pages on either side of them. They are pages that were not free, nor held
    /// out.
    pub fn give(&mut self, extent: Extent) {
        if extent.1 == 0 {
            return;
        }
        let joined = self.join(extent);
        let said = self.said_of(joined);
        self.tell_joined(extent, said);
    }

    /// Pages taken from the free extent `within` are no longer free as a commit says it: of the run `within` lay
    /// in, which is found from its ends, what was taken of it being free no longer. Of no pages, nothing is said:
    /// they are of no run, and beside something held out the run would be said in two.
    fn took(&mut self, taken: Extent, within: Extent) {
        if taken.1 == 0 {
            return;
        }
        let said = self.said_of(within);
        self.tell_cut(taken, said);
    }

    /// Make pages free as [`Space::give`] does, and nothing more: what they are as a commit says it is as it was.
    /// It says the free extent they are of.
    fn join(&mut self, (mut first, mut pages): Extent) -> Extent {
        if pages == 0 {
            return (first, pages);
        }
        self.look(2);
        debug_assert!(
            self.free.range(..first + pages).next_back().is_none_or(|(&at, &held)| at + held <= first),
            "pages {first}..{} are given, and some of them are free",
            first + pages
        );
        if let Some((&before, &held)) = self.free.range(..first).next_back()
            && before + held == first
        {
            self.remove(before, held);
            (first, pages) = (before, held + pages);
        }
        if let Some(&held) = self.free.get(&(first + pages)) {
            self.remove(first + pages, held);
            pages += held;
        }
        self.insert(first, pages);
        (first, pages)
    }

    /// Take `pages` pages one after another from the smallest free extent that holds them, the lowest of those
    /// that are as small, and say which is the first: or nothing, if no extent holds them.
    pub fn take(&mut self, pages: u64) -> Option<u64> {
        self.look(1);
        let &(held, first) = self.sizes.range((pages, 0)..).next()?;
        self.remove(first, held);
        if held > pages {
            self.insert(first + pages, held - pages);
        }
        self.took((first, pages), (first, held));
        Some(first)
    }

    /// Take the one page `page` if a free extent begins there, and say whether one did: the page past the last a
    /// commit writes, which is in use, so the page past it is free only as the first of an extent (W3b).
    pub fn take_head(&mut self, page: u64) -> bool {
        self.look(1);
        let Some(&held) = self.free.get(&page) else { return false };
        self.remove(page, held);
        if held > 1 {
            self.insert(page + 1, held - 1);
        }
        self.took((page, 1), (page, held));
        true
    }

    /// Take `pages` pages one after another from the lowest free extent that holds them, and say which is the first: or
    /// nothing, if no extent holds them.
    pub fn take_lowest(&mut self, pages: u64) -> Option<u64> {
        let (first, held) = self.free().find(|&(_, held)| held >= pages)?;
        self.remove(first, held);
        if held > pages {
            self.insert(first + pages, held - pages);
        }
        self.took((first, pages), (first, held));
        Some(first)
    }

    /// Take the largest free extent, whole, the lowest of those that are as large: or nothing, if nothing is free.
    pub fn take_largest(&mut self) -> Option<Extent> {
        self.look(2);
        let &(pages, _) = self.sizes.iter().next_back()?;
        let &(_, first) = self.sizes.range((pages, 0)..).next()?;
        self.remove(first, pages);
        self.took((first, pages), (first, pages));
        Some((first, pages))
    }

    /// Hold out what is free of these extents, or comes to be, and let back what was held out before: none of it is
    /// given out.
    pub fn hold_out(&mut self, leased: &[Extent]) {
        // A lease of no pages holds nothing out.
        self.leased = leased.iter().filter(|(_, pages)| *pages > 0).copied().collect();
        self.hold_out_again();
    }

    /// What was held out is free, and what is free of what is leased is held out: each found by where it lies, so
    /// a lease's beginning and its end look at what is free under it and at no more.
    fn hold_out_again(&mut self) {
        for extent in core::mem::take(&mut self.out) {
            self.join(extent);
        }
        for (first, pages) in self.leased.clone() {
            self.hold_out_within(first, first + pages);
        }
    }

    /// Hold out what is free of the pages from `from` up to `to`: each free extent with a page among them, the
    /// highest first, is cut to what of it is not among them.
    fn hold_out_within(&mut self, from: u64, to: u64) {
        let over: Vec<Extent> = self
            .free
            .range(..to)
            .rev()
            .take_while(|&(&at, &held)| at + held > from)
            .map(|(&at, &held)| (at, held))
            .collect();
        self.look(over.len() as u64);
        for (at, held) in over {
            self.remove(at, held);
            let (from, to) = (from.max(at), to.min(at + held));
            if at < from {
                self.insert(at, from - at);
            }
            if to < at + held {
                self.insert(to, at + held - to);
            }
            self.out.push((from, to - from));
        }
    }

    /// Take an extent out of what is held out: it is the tree's. What else of what held it out is free, unless something
    /// still leased has it.
    pub fn claim(&mut self, (first, pages): Extent) {
        let end = first + pages;
        self.look(self.out.len() as u64);
        let over: Vec<Extent> =
            self.out.iter().copied().filter(|&held_out| overlap(held_out, (first, pages))).collect();
        for (at, held) in over {
            // The run it lies in, found while it is held out yet: what of it is this extent is no longer free as a
            // commit says it.
            let said = self.said_of((at, held));
            self.out.retain(|&held_out| held_out != (at, held));
            let (from, to) = (first.max(at), end.min(at + held));
            self.tell_cut((from, to - from), said);
            // What of it is not this extent is free, held out again below if it is leased yet.
            // A piece of no pages is joined as nothing.
            self.join((at, first.saturating_sub(at).min(held)));
            self.join((end.max(at), (at + held).saturating_sub(end.max(at))));
        }
        self.hold_out_again();
    }

    /// The free extents, with what is held out among them: what a commit says is free.
    #[must_use]
    pub fn free_and_out(&self) -> Vec<Extent> {
        self.told().collect()
    }

    /// The free extents, with what is held out among them, in the order they lie in: what a commit says is free.
    pub fn told(&self) -> impl Iterator<Item = Extent> + '_ {
        self.runs_from(0)
    }

    /// The runs of the extents free or held out that begin at `page` or after, in the order they lie in: each free
    /// extent looked at as it is come to, and the few held out looked at once. A run is what a commit says is
    /// free, but for the first, which is the end of one if something free or held out before `page` ends where it
    /// begins.
    fn runs_from(&self, page: u64) -> impl Iterator<Item = Extent> + '_ {
        let mut out: Vec<Extent> = self.out.iter().copied().filter(|&(first, _)| first >= page).collect();
        out.sort_unstable();
        self.look(self.out.len() as u64);
        let mut out = out.into_iter().peekable();
        let mut free = self.free.range(page..).map(|(&first, &pages)| (first, pages)).peekable();
        let mut run: Option<Extent> = None;
        // With nothing held out a free extent is a run, no two touching, and the one after it is not looked at.
        let alone = self.out.is_empty();
        core::iter::from_fn(move || {
            if alone {
                return free.next().inspect(|_| self.look(1));
            }
            loop {
                let lowest_is_free = match (free.peek(), out.peek()) {
                    (Some(free), Some(out)) => free.0 < out.0,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => return run.take(),
                };
                let next = if lowest_is_free {
                    self.look(1);
                    free.next()
                } else {
                    out.next()
                }?;
                match run {
                    Some((first, pages)) if first + pages == next.0 => run = Some((first, pages + next.1)),
                    Some(whole) => {
                        run = Some(next);
                        return Some(whole);
                    }
                    None => run = Some(next),
                }
            }
        })
    }

    /// Hold the space to what it is said to be, for a check to ask after each change: no extent of no pages, free,
    /// held out, waiting or told; the free extents and the told ones each none touching another; the free extents the
    /// same by where they are and by how long; and the pages waiting under each commit counted as they are.
    ///
    /// # Panics
    ///
    /// Where it is not.
    #[doc(hidden)]
    pub fn assert_whole(&self) {
        let lists = [
            // Read from the maps, and not counted as looked at: this is a check, not an operation.
            ("free", self.free.iter().map(|(&first, &pages)| (first, pages)).collect::<Vec<_>>()),
            ("held out", self.out.clone()),
        ];
        for (what, extents) in &lists {
            assert!(extents.iter().all(|(_, pages)| *pages > 0), "an extent of no pages {what}: {extents:?}");
        }
        let free = &lists[0].1;
        assert!(free.windows(2).all(|two| two[0].0 + two[0].1 < two[1].0), "free extents touch: {free:?}");
        let sizes: BTreeSet<(u64, u64)> = self.free.iter().map(|(&first, &pages)| (pages, first)).collect();
        assert_eq!(self.sizes, sizes, "the free extents by how long are those by where");
        // What a commit says is free is what is free and what is held out, joined: no page is both.
        let all = joined(lists[0].1.iter().chain(&lists[1].1).copied().collect());
        let pages = |extents: &[Extent]| extents.iter().map(|(_, pages)| pages).sum::<u64>();
        assert_eq!(pages(&all), pages(&lists[0].1) + pages(&lists[1].1), "a page is free and held out: {lists:?}");
        // Read as it is said, and not counted as looked at where looks are counted: this is a check.
        #[cfg(debug_assertions)]
        let said = self.unlooked(|| self.told().collect::<Vec<_>>());
        #[cfg(not(debug_assertions))]
        let said = self.told().collect::<Vec<_>>();
        assert_eq!(said, all, "what a commit says is free");
        if !self.apart() {
            assert!(self.out.is_empty(), "something is held out with nothing leased: {:?}", self.out);
        }
        for (commit, extents) in &self.queued {
            assert!(extents.iter().all(|(_, pages)| *pages > 0), "an extent of no pages waits: {extents:?}");
            let pages: u64 = extents.iter().map(|(_, pages)| pages).sum();
            assert_eq!(self.queued_pages.get(commit), Some(&pages), "the pages waiting under {commit}");
        }
        assert_eq!(self.queued_pages.len(), self.queued.len(), "a count of pages waiting under no commit");
        let old: u64 = self.queued_pages.range(..YOUNG).map(|(_, pages)| pages).sum();
        assert_eq!(self.waiting_old, old, "the count of pages waiting, not young");
    }

    /// How many extents [`Space::free_and_out`] can come to, at most.
    #[must_use]
    pub fn most_free(&self) -> usize {
        self.free.len() + self.out.len()
    }

    /// The first page of the smallest free extent that holds `pages` pages, the lowest of those that are as small, if one
    /// does. It stays free.
    #[must_use]
    pub fn smallest(&self, pages: u64) -> Option<u64> {
        self.look(1);
        self.sizes.range((pages, 0)..).next().map(|&(_, first)| first)
    }

    /// What waits under a commit comes to, or stops: what was said of it is what changed, undone.
    fn wait(&mut self, entry: (u64, Extent), waits: bool) {
        let (to, from) = if waits {
            self.count(entry.0, entry.1.1, true);
            (&mut self.changed.waiting_in, &mut self.changed.waiting_out)
        } else {
            (&mut self.changed.waiting_out, &mut self.changed.waiting_in)
        };
        if !from.remove(&entry) {
            to.insert(entry);
        }
    }

    /// Have pages wait that `commit` stopped using.
    pub fn queue(&mut self, commit: u64, extent: Extent) {
        if extent.1 > 0 {
            self.queued.entry(commit).or_default().push(extent);
            self.wait((commit, extent), true);
            self.step(Step::Queued(commit));
        }
    }

    /// Have pages wait young that `commit` stopped using: born after every checkpoint held.
    pub fn queue_young(&mut self, commit: u64, extent: Extent) {
        debug_assert_eq!(commit & YOUNG, 0, "a commit's number has no young bit");
        self.queue(commit | YOUNG, extent);
    }

    /// Make free what every commit up to `oldest` stopped using, `oldest` being the oldest commit anything holds.
    /// What waits young is not reached.
    pub fn release(&mut self, oldest: u64) {
        debug_assert_eq!(oldest & YOUNG, 0, "a commit's number has no young bit");
        while let Some(commit) = self.queued.first_key_value().map(|(commit, _)| *commit).filter(|at| *at <= oldest) {
            self.release_under(commit);
        }
    }

    /// Make free what waits young that every commit up to `oldest` stopped using, `oldest` being the oldest commit a
    /// reader, a root kept or the newest commit holds: no checkpoint's tree has it.
    pub fn release_young(&mut self, oldest: u64) {
        debug_assert_eq!(oldest & YOUNG, 0, "a commit's number has no young bit");
        while let Some(commit) = self.queued.range(YOUNG..=YOUNG | oldest).next().map(|(commit, _)| *commit) {
            self.release_under(commit);
        }
    }

    /// Make free everything that waits under `commit`, which something does.
    fn release_under(&mut self, commit: u64) {
        let extents = self.queued.remove(&commit).expect("something waits under it");
        self.look(extents.len() as u64);
        #[cfg(debug_assertions)]
        self.released.0.set(self.released.0.get() + extents.len() as u64);
        let pages = extents.iter().map(|&(_, pages)| pages).sum();
        self.count(commit, pages, false);
        for &extent in &extents {
            self.wait((commit, extent), false);
        }
        self.step(Step::Released(commit, extents.clone()));
        for extent in extents {
            self.give(extent);
        }
        // A replay releases what waited in its checkpoint, and some of that is free by the newest commit and leased.
        if !self.leased.is_empty() {
            self.hold_out_again();
        }
    }

    /// Hold out again what is free of what is leased, after pages were given that a lease lies on: a replay holds out
    /// what the records ahead of it name, and a write it replays may let go of a value whose pages one of those records
    /// leased again.
    pub fn hold_out_given(&mut self) {
        if !self.leased.is_empty() {
            self.hold_out_again();
        }
    }

    /// The free extents, in the order they lie in.
    pub fn free(&self) -> impl Iterator<Item = Extent> + '_ {
        self.free.iter().map(|(&first, &pages)| {
            self.look(1);
            (first, pages)
        })
    }

    /// What is waiting: the commit that stopped using it, and the pages.
    pub fn queued(&self) -> impl Iterator<Item = (u64, Extent)> + '_ {
        self.queued.iter().flat_map(move |(&commit, extents)| {
            extents.iter().map(move |&extent| {
                self.look(1);
                (commit, extent)
            })
        })
    }

    /// How many pages wait under the commits up to `oldest`, or under any if none is named, and not young: what
    /// waits for a checkpoint. Of all that waits not young, a count is kept as it waits and stops waiting. With a
    /// commit held, the commits up to it, which are those since the last checkpoint, and the commits after it, which
    /// are those since the oldest reader, are walked in step, and the walk that ends first answers: its cost is one
    /// look at a commit for each of the fewer, and either may be long while the other is short.
    #[must_use]
    pub fn waiting(&self, oldest: Option<u64>) -> u64 {
        let Some(oldest) = oldest.filter(|oldest| *oldest < YOUNG - 1) else {
            return self.waiting_old;
        };
        let (mut before, mut after) = (self.queued_pages.range(..=oldest), self.queued_pages.range(oldest + 1..YOUNG));
        let (mut up_to, mut since) = (0, 0);
        // Each turn takes a commit from each side, so the walk ends by the time the commits that wait run out.
        for _ in 0..=self.queued_pages.len() {
            match before.next() {
                Some((_, pages)) => up_to += pages,
                None => return up_to,
            }
            self.look(1);
            match after.next() {
                Some((_, pages)) => since += pages,
                None => return self.waiting_old - since,
            }
            self.look(1);
        }
        unreachable!("the commits that wait ran out")
    }

    /// That `pages` more wait under `commit`, or stopped waiting under it: counted under it, and among those not young.
    fn count(&mut self, commit: u64, pages: u64, waits: bool) {
        let old = if commit & YOUNG == 0 { pages } else { 0 };
        if waits {
            *self.queued_pages.entry(commit).or_default() += pages;
            self.waiting_old += old;
        } else {
            let under = self.queued_pages.get_mut(&commit).expect("what stops waiting is counted");
            *under -= pages;
            if *under == 0 {
                self.queued_pages.remove(&commit);
            }
            self.waiting_old -= old;
        }
    }

    /// How many pages are free.
    #[must_use]
    pub fn free_pages(&self) -> u64 {
        self.free.values().inspect(|_| self.look(1)).sum()
    }

    /// How many pages are held out: free, and leased.
    #[must_use]
    pub fn held_out_pages(&self) -> u64 {
        self.out.iter().inspect(|_| self.look(1)).map(|(_, pages)| pages).sum()
    }

    /// How many pages wait, under any commit, young or not.
    #[must_use]
    pub fn waiting_pages(&self) -> u64 {
        self.queued_pages.values().inspect(|_| self.look(1)).sum()
    }

    /// How many pages wait under the commits after `after`, young or not: those a read of `after` holds back, since
    /// what waits is let go of by the number of the commit that stopped using it, and none after a read's is while
    /// the read is held.
    #[must_use]
    pub fn waiting_after(&self, after: u64) -> u64 {
        self.queued_pages
            .iter()
            .inspect(|_| self.look(1))
            .filter(|(commit, _)| **commit & !YOUNG > after)
            .map(|(_, pages)| pages)
            .sum()
    }

    /// What changed since the space was last said.
    #[must_use]
    pub fn changed(&self) -> &Changed {
        &self.changed
    }

    /// What the space was when it was last said: what is so now, with what changed since undone.
    #[must_use]
    pub fn as_said(&self) -> (BTreeSet<Extent>, BTreeSet<(u64, Extent)>) {
        let mut free: BTreeSet<Extent> = self.told().collect();
        let mut waiting: BTreeSet<(u64, Extent)> = self.queued().collect();
        for extent in &self.changed.free_in {
            free.remove(extent);
        }
        free.extend(self.changed.free_out.iter().copied());
        for entry in &self.changed.waiting_in {
            waiting.remove(entry);
        }
        waiting.extend(self.changed.waiting_out.iter().copied());
        (free, waiting)
    }

    /// Whether `extent` is free as a commit says it, whole: an extent of [`Space::told`]. Something free or held out
    /// begins where it does, and the run that lies in is the extent.
    #[must_use]
    pub fn is_told(&self, (first, pages): Extent) -> bool {
        self.look(1);
        if self.out.is_empty() {
            return self.free.get(&first) == Some(&pages);
        }
        let begins = self
            .free
            .get(&first)
            .copied()
            .or_else(|| self.out.iter().find(|&&(at, _)| at == first).map(|&(_, held)| held));
        begins.is_some_and(|held| self.said_of((first, held)) == (first, pages))
    }

    /// The extents free as a commit says it that begin before `page`, the nearest first.
    pub fn told_before(&self, page: u64) -> impl Iterator<Item = Extent> + '_ {
        let mut out: Vec<Extent> = self.out.iter().copied().filter(|&(first, _)| first < page).collect();
        out.sort_unstable();
        self.look(self.out.len() as u64);
        let mut free = self.free.range(..page).rev().map(|(&first, &pages)| (first, pages)).peekable();
        let mut run: Option<Extent> = None;
        // The nearest may go on past `page`, through what is free or held out from there: it is said whole.
        let mut nearest = !self.out.is_empty();
        // With nothing held out a free extent is a run, no two touching, and the one before it is not looked at.
        let alone = self.out.is_empty();
        core::iter::from_fn(move || {
            if alone {
                return free.next().inspect(|_| self.look(1));
            }
            loop {
                let highest_is_free = match (free.peek(), out.last()) {
                    (Some(free), Some(out)) => free.0 > out.0,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => break,
                };
                let next = if highest_is_free {
                    self.look(1);
                    free.next()
                } else {
                    out.pop()
                }?;
                match run {
                    Some((first, pages)) if next.0 + next.1 == first => run = Some((next.0, pages + next.1)),
                    Some(_) => {
                        let whole = run.replace(next);
                        return if core::mem::take(&mut nearest) { whole.map(|run| self.said_of(run)) } else { whole };
                    }
                    None => run = Some(next),
                }
            }
            let whole = run.take();
            if core::mem::take(&mut nearest) { whole.map(|run| self.said_of(run)) } else { whole }
        })
    }

    /// The extents free as a commit says it that begin at `page` or after, the nearest first.
    pub fn told_from(&self, page: u64) -> impl Iterator<Item = Extent> + '_ {
        let mut runs = self.runs_from(page).peekable();
        // The first is not one that begins at `page` or after, if it is the end of one that began before.
        if !self.out.is_empty() && runs.peek().is_some_and(|&(first, _)| self.touched_before(first)) {
            runs.next();
        }
        runs
    }

    /// What waits under `commit`, each looked at.
    pub fn waiting_under(&self, commit: u64) -> impl Iterator<Item = Extent> + '_ {
        self.queued.get(&commit).into_iter().flatten().inspect(|_| self.look(1)).copied()
    }

    /// Have the space be as it was last said, with `changed` done, as a process that follows another's commits reads
    /// it from their chain (W7): what changed since it was said is undone first, as [`Space::as_said`] has it, and then
    /// what `changed` says is done. What it says stopped being free was, as a commit said it, an extent of
    /// [`Space::told`] whole; what came to be was not, and touches none that is after; what stopped waiting waited, and
    /// what came to did not. Whoever read it held it to that. Each is done where it is: an extent that stopped being
    /// free leaves what is free and what is held out where it lay, and one that came to be is free, with what is leased
    /// of it held out. So it is as long as what changed on either side and the leases, and not as what is free. The
    /// space is then said.
    ///
    /// # Panics
    ///
    /// With a mark kept: a follower has no write open.
    pub fn follow(&mut self, changed: &Changed) {
        assert!(self.undo.is_none(), "a space is followed with no mark kept");
        let since = core::mem::take(&mut self.changed);
        let undone = Changed {
            free_out: since.free_in,
            free_in: since.free_out,
            waiting_out: since.waiting_in,
            waiting_in: since.waiting_out,
        };
        self.change(&undone);
        self.change(changed);
        self.said();
    }

    /// Do what `changed` says, held to it as [`Space::follow`] says.
    fn change(&mut self, changed: &Changed) {
        for &(first, pages) in &changed.free_out {
            #[cfg(debug_assertions)]
            debug_assert!(
                self.unlooked(|| self.is_told((first, pages))),
                "{first}..{} was free as a commit says it",
                first + pages
            );
            self.look(1);
            self.tell((first, pages), false);
            // Its pages are free, or held out, and every extent of either that has one lies within it: none touches
            // another extent free as a commit says it.
            let free: Vec<Extent> = self.free.range(first..first + pages).map(|(&at, &held)| (at, held)).collect();
            self.look(free.len() as u64);
            for (at, held) in free {
                self.remove(at, held);
            }
            self.look(self.out.len() as u64);
            self.out.retain(|&extent| !overlap(extent, (first, pages)));
        }
        // What stops waiting under a commit is taken from what waits under it at once, each of that looked at once:
        // a release takes all of it, and an entry at a time would look at what waits under it again for each.
        let mut leaving: BTreeMap<u64, BTreeSet<Extent>> = BTreeMap::new();
        for &(commit, extent) in &changed.waiting_out {
            leaving.entry(commit).or_default().insert(extent);
        }
        for (commit, extents) in leaving {
            let under = self.queued.get_mut(&commit).expect("what stopped waiting waited");
            let had = under.len();
            under.retain(|extent| !extents.contains(extent));
            assert_eq!(had - under.len(), extents.len(), "what stopped waiting waited");
            let left = under.is_empty();
            self.look(had as u64);
            if left {
                self.queued.remove(&commit);
            }
            self.count(commit, extents.iter().map(|&(_, pages)| pages).sum(), false);
            for extent in extents {
                self.wait((commit, extent), false);
            }
        }
        for &extent in &changed.free_in {
            self.look(1);
            self.tell(extent, true);
            self.join(extent);
            self.hold_out_of(extent);
        }
        for &(commit, extent) in &changed.waiting_in {
            self.queue(commit, extent);
        }
    }

    /// Hold out what is leased of `extent`, which is free: what [`Space::hold_out`] does, for it alone.
    fn hold_out_of(&mut self, (first, pages): Extent) {
        self.look(self.leased.len() as u64);
        for (at, held) in self.leased.clone() {
            let (from, to) = (first.max(at), (first + pages).min(at + held));
            if from < to {
                self.hold_out_within(from, to);
            }
        }
    }

    /// What is so now is said: nothing has changed since.
    pub fn said(&mut self) {
        let changed = core::mem::take(&mut self.changed);
        if self.undo.is_some() {
            self.step(Step::Said(Box::new(changed)));
        }
    }

    /// Keep what undoes each change from here, for [`Space::back`]. Marks do not nest: one is taken with none kept.
    pub fn mark(&mut self) {
        assert!(self.undo.is_none(), "a mark is taken with none kept");
        let steps = core::mem::take(&mut self.room);
        self.undo = Some(Undo { steps, leased: self.leased.clone(), out: self.out.clone() });
    }

    /// Whether a mark is kept: whether [`Space::back`] goes back to anything.
    #[must_use]
    pub fn is_marked(&self) -> bool {
        self.undo.is_some()
    }

    /// Keep what changed since the mark, and no longer what undoes it.
    pub fn keep(&mut self) {
        if let Some(Undo { steps, .. }) = self.undo.take() {
            self.keep_room(steps);
        }
    }

    /// Keep the room `steps` has for the changes since the next mark, and none of them: unless it is room for more
    /// than [`ROOM`], which one long write asked for and the writes after it are not to hold.
    fn keep_room(&mut self, mut steps: Vec<Step>) {
        if steps.capacity() <= ROOM {
            steps.clear();
            self.room = steps;
        }
    }

    /// Have the space be as it was at the mark, and keep nothing more. With no mark, nothing changes.
    pub fn back(&mut self) {
        let Some(Undo { mut steps, leased, out }) = self.undo.take() else {
            return;
        };
        for step in steps.drain(..).rev() {
            match step {
                Step::Freed((first, pages)) => self.remove(first, pages),
                Step::Unfreed((first, pages)) => self.insert(first, pages),
                Step::Told(extent) => self.tell(extent, false),
                Step::Untold(extent) => self.tell(extent, true),
                Step::Queued(commit) => {
                    let under = self.queued.get_mut(&commit).expect("what was queued waits");
                    let extent = under.pop().expect("what was queued waits");
                    if under.is_empty() {
                        self.queued.remove(&commit);
                    }
                    self.wait((commit, extent), false);
                    self.count(commit, extent.1, false);
                }
                Step::Released(commit, extents) => {
                    for &extent in &extents {
                        self.wait((commit, extent), true);
                    }
                    self.queued.insert(commit, extents);
                }
                Step::Said(changed) => self.changed = *changed,
            }
        }
        self.keep_room(steps);
        (self.leased, self.out) = (leased, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A space made whole by its own calls, then broken by hand in one way: the check says it is not whole.
    fn broken(by: impl FnOnce(&mut Space)) {
        let mut space = Space::new();
        space.give((0, 4));
        space.give((10, 2));
        space.queue(3, (20, 2));
        space.assert_whole();
        by(&mut space);
        space.assert_whole();
    }

    #[test]
    #[should_panic(expected = "an extent of no pages free")]
    fn a_free_extent_of_no_pages_is_not_whole() {
        broken(|space| space.insert(30, 0));
    }

    #[test]
    #[should_panic(expected = "an extent of no pages held out")]
    fn an_extent_of_no_pages_held_out_is_not_whole() {
        broken(|space| space.out.push((30, 0)));
    }

    #[test]
    #[should_panic(expected = "something is held out with nothing leased")]
    fn an_extent_held_out_with_nothing_leased_is_not_whole() {
        broken(|space| space.out.push((30, 2)));
    }

    #[test]
    #[should_panic(expected = "free extents touch")]
    fn two_free_extents_that_touch_are_not_whole() {
        broken(|space| space.insert(4, 1));
    }

    #[test]
    #[should_panic(expected = "the free extents by how long are those by where")]
    fn a_free_extent_not_found_by_how_long_is_not_whole() {
        broken(|space| {
            space.free.insert(30, 2);
        });
    }

    #[test]
    #[should_panic(expected = "an extent of no pages waits")]
    fn an_extent_of_no_pages_waiting_is_not_whole() {
        broken(|space| space.queued.entry(3).or_default().push((40, 0)));
    }

    #[test]
    #[should_panic(expected = "the pages waiting under 3")]
    fn pages_waiting_miscounted_are_not_whole() {
        broken(|space| space.queued.entry(3).or_default().push((40, 1)));
    }

    /// The figure written before it was built: how many pages wait, not young, is a count kept as they wait and stop
    /// waiting, and asked of it looks at no commit up to the oldest one held, only at those after it, which are the few
    /// since the oldest reader. Five hundred commits wait, one page each, and one more young: asked with nothing held,
    /// and with the newest held, nothing is looked at; with half held, the half after it. Since review (#449), the two
    /// sides are walked in step: with the newest held one look a side, and with half held as many on each.
    #[cfg(debug_assertions)]
    #[test]
    fn what_waits_is_counted_without_looking_at_every_commit_it_waits_under() {
        let mut space = Space::new();
        for commit in 1..=500 {
            space.queue(commit, (commit * 2, 1));
        }
        space.queue_young(501, (2_000, 3));
        let looked = space.looked();
        assert_eq!(space.waiting(None), 500);
        assert_eq!(space.looked() - looked, 0, "commits looked at for what waits with none held");
        assert_eq!(space.waiting(Some(500)), 500);
        assert!(space.looked() - looked <= 2, "commits looked at for what waits under every one held");
        let looked = space.looked();
        assert_eq!(space.waiting(Some(250)), 250);
        assert!(space.looked() - looked <= 2 * 250 + 1, "commits looked at for what waits up to the 250th of 500");
        // Released, undone and said again: the count follows.
        space.release(100);
        assert_eq!(space.waiting(None), 400);
        space.assert_whole();
    }

    /// Found in review of the runs piece (#449): asked with the oldest commit held, what waits was taken from the count
    /// by a walk of every commit after it, which behind a reader held long is one longer each commit, and every commit
    /// asks. Five hundred commits wait behind a reader of the first: master looked at 1, the piece at 499. Asked at
    /// each of them as it is made, what is looked at is no more than twice the commits, not their square; and with
    /// the newest held, one.
    #[cfg(debug_assertions)]
    #[test]
    fn what_waits_behind_a_reader_held_long_is_counted_without_looking_at_every_commit_since() {
        let mut space = Space::new();
        let looked = space.looked();
        for commit in 1..=500 {
            space.queue(commit, (commit * 2, 1));
            assert_eq!(space.waiting(Some(1)), 1);
        }
        assert!(
            space.looked() - looked <= 2 * 500,
            "looked at {} for 500 asks behind the first",
            space.looked() - looked
        );
        let looked = space.looked();
        assert_eq!(space.waiting(Some(1)), 1);
        assert!(space.looked() - looked <= 2, "looked at {} behind the first of 500", space.looked() - looked);
        let looked = space.looked();
        assert_eq!(space.waiting(Some(500)), 500);
        assert!(space.looked() - looked <= 2, "looked at {} with the newest of 500 held", space.looked() - looked);
    }

    /// The figure written before it was built (W46): while nothing is held out, what a commit says is free is what
    /// is free, and is not kept or looked at apart. A give looks at the two extents beside what it gives, where it
    /// looked at those two and at the two beside it of what a commit says; a take looks at the extent it takes from,
    /// where it looked at that and at the one a commit says it lies in. A lease that holds nothing out changes
    /// neither: it was as many again while anything was leased.
    #[cfg(debug_assertions)]
    #[test]
    fn what_a_commit_says_is_free_is_not_looked_at_apart_from_what_is_free() {
        let mut space = Space::new();
        for leased in [false, true] {
            // A lease of pages none of which is free holds nothing out, and is a lease.
            space.hold_out(if leased { &[(20_000, 4)] } else { &[] });
            for at in 0..1000 {
                space.give((at * 8, 2));
            }
            let (gives, takes) = (2, 1);
            let looked = space.looked();
            for at in 0..1000 {
                space.give((at * 8 + 2, 1));
            }
            assert_eq!(space.looked() - looked, gives * 1000, "looked at for a thousand gives, leased: {leased}");
            space.assert_whole();
            assert_eq!(space.free_and_out(), space.free().collect::<Vec<_>>(), "nothing is held out, leased: {leased}");
            let looked = space.looked();
            assert_eq!(space.take_largest(), Some((0, 3)), "the lowest of the largest, leased: {leased}");
            assert_eq!(space.looked() - looked, 1 + takes, "looked at for the largest, leased: {leased}");
            let looked = space.looked();
            for at in 1..1000 {
                assert_eq!(space.take(2), Some(at * 8), "the lowest of the smallest that hold two, leased: {leased}");
                assert!(space.take_head(at * 8 + 2), "the page after them, leased: {leased}");
            }
            assert_eq!(space.looked() - looked, takes * 2 * 999, "looked at for the takes, leased: {leased}");
            assert_eq!(space.free_and_out(), [], "all of it is taken, leased: {leased}");
            space.assert_whole();
        }
    }

    /// A lease begun, claimed and ended looks at what is free under it and at no more (#459's review). A value too
    /// long for a cell is staged under a lease, one for each such value, and the space of a database of the rows'
    /// shape has 44,000 free extents.
    #[cfg(debug_assertions)]
    #[test]
    fn a_lease_begun_claimed_and_ended_looks_at_what_is_free_under_it_and_at_no_more() {
        let mut space = Space::new();
        for at in 0..44_000 {
            space.give((at * 4, 2));
        }
        let looked = space.looked();
        for nth in 0..100 {
            let staged = (nth * 400, 2);
            space.hold_out(&[staged]);
            assert_eq!(space.unlooked(|| space.free_pages()), 2 * 44_000 - 2 * (nth + 1), "its pages are held out");
            space.claim(staged);
            space.hold_out(&[]);
        }
        let looked = space.looked() - looked;
        assert!(looked <= 1_500, "{looked} extents looked at for a hundred leases");
        space.assert_whole();
    }

    /// What waits, asked up to any number there is: past every commit's it is all that waits and is not young, and what
    /// is young is never of it. An extent of no pages is none of a run, wherever it lies.
    #[test]
    fn what_waits_up_to_a_young_number_is_all_that_is_not_young_and_no_run_is_of_no_pages() {
        let mut space = Space::new();
        space.queue(3, (20, 2));
        space.queue(7, (30, 4));
        space.queue_young(5, (40, 8));
        for (oldest, waits) in [(2, 0), (3, 2), (6, 2), (7, 6), (YOUNG - 1, 6), (YOUNG, 6), (YOUNG | 5, 6)] {
            assert_eq!(space.waiting(Some(oldest)), waits, "up to {oldest}");
        }
        assert_eq!(space.waiting(None), 6);
        assert_eq!(joined(alloc::vec![(5, 0), (2, 1), (3, 2), (9, 1), (12, 0)]), [(2, 3), (9, 1)]);
    }

    /// The room a mark's changes took is the next mark's, unless it is more than a mark is to hold.
    #[test]
    fn the_room_for_what_undoes_a_mark_is_kept_for_the_next_unless_it_is_too_much() {
        let mut space = Space::new();
        space.mark();
        space.give((2, 3));
        space.keep();
        assert!(space.room.is_empty() && space.room.capacity() > 0, "its room is kept, with nothing in it");
        space.keep_room(Vec::with_capacity(ROOM + 1));
        assert!(space.room.capacity() <= ROOM, "more room than a mark is to hold is not kept");
    }

    /// A look for what begins from a page, with something held out, is at each extent held out twice, to merge them and
    /// to see whether one ends at the page, and at each free one it gives.
    #[cfg(debug_assertions)]
    #[test]
    fn what_begins_from_a_page_is_looked_for_once_among_what_is_held_out_and_once_more_for_its_beginning() {
        let mut space = Space::new();
        (0..8).for_each(|at| space.give((at * 10, 4)));
        space.hold_out(&[(0, 2), (10, 2), (20, 2)]);
        let looked = space.looked();
        assert_eq!(space.told_from(40).next(), Some((40, 4)));
        // Three held out to merge; the free extent found and the one after it, which ends its run; three held out
        // again and the free one before the page, for whether it is a beginning.
        assert_eq!(space.looked() - looked, 3 + 2 + 3 + 1);
    }

    /// What a commit says is free beside something held out is the run of both, found where they lie: a give
    /// against what is held out says the run it joined, a take from the run says what is left of it, an extent is
    /// said whole only as a run, and the runs before a page and from it are runs, wherever in one the page is.
    #[test]
    fn what_is_free_beside_what_is_held_out_is_said_as_the_run_of_both() {
        let mut space = Space::new();
        for extent in [(0, 2), (10, 2), (20, 1), (30, 4)] {
            space.give(extent);
        }
        space.said();
        space.hold_out(&[(10, 2), (32, 2)]);
        assert_eq!(space.free().collect::<Vec<_>>(), [(0, 2), (20, 1), (30, 2)], "what is leased is held out");
        assert_eq!(space.free_and_out(), [(0, 2), (10, 2), (20, 1), (30, 4)], "and is free as a commit says it");
        assert_eq!(space.changed(), &Changed::default(), "holding out says nothing");
        // A page given against what is held out: the run is said, and what was held out is no extent of its own.
        space.give((12, 1));
        assert_eq!(space.free_and_out(), [(0, 2), (10, 3), (20, 1), (30, 4)]);
        assert_eq!(space.changed().free_out.iter().copied().collect::<Vec<_>>(), [(10, 2)]);
        assert_eq!(space.changed().free_in.iter().copied().collect::<Vec<_>>(), [(10, 3)]);
        for (extent, told) in [((10, 3), true), ((10, 2), false), ((12, 1), false), ((11, 2), false), ((30, 4), true)] {
            assert_eq!(space.is_told(extent), told, "{extent:?}");
        }
        for (extent, told) in [((30, 2), false), ((32, 2), false), ((0, 2), true), ((20, 1), true), ((21, 1), false)] {
            assert_eq!(space.is_told(extent), told, "{extent:?}");
        }
        let before = |page| space.told_before(page).collect::<Vec<_>>();
        let from = |page| space.told_from(page).collect::<Vec<_>>();
        assert_eq!(before(10), [(0, 2)]);
        for page in [11, 12, 13, 20] {
            assert_eq!(before(page), [(10, 3), (0, 2)], "before {page}: a run that began before it, whole");
        }
        assert_eq!(before(33), [(30, 4), (20, 1), (10, 3), (0, 2)]);
        assert_eq!(before(31), [(30, 4), (20, 1), (10, 3), (0, 2)], "what is held out after a page is of its run");
        assert_eq!(from(10), [(10, 3), (20, 1), (30, 4)]);
        for page in [11, 12, 13] {
            assert_eq!(from(page), [(20, 1), (30, 4)], "from {page}: the end of a run that began before is none");
        }
        assert_eq!(from(30), [(30, 4)]);
        assert_eq!(from(31), [], "what is held out from 32 is the end of the run from 30");
        assert_eq!(from(32), []);
        // A take of no pages from the free extent of the run says nothing: it would say the run in two.
        let was = space.changed().clone();
        assert_eq!(space.take(0), Some(12), "the lowest of the smallest");
        assert_eq!(space.changed(), &was, "no pages taken, and nothing said");
        assert_eq!(space.free_and_out(), [(0, 2), (10, 3), (20, 1), (30, 4)]);
        // A page taken from the run: what is left of it is said, the part held out an extent of its own again.
        assert!(space.take_head(12));
        assert_eq!(space.free_and_out(), [(0, 2), (10, 2), (20, 1), (30, 4)]);
        assert_eq!(space.changed(), &Changed::default(), "given and taken, it is as it was said");
        // A take of no pages, from the free extent against what is held out, says nothing.
        assert_eq!(space.take(0), Some(20));
        assert_eq!(space.take_lowest(0), Some(0));
        let was = space.changed().clone();
        space.give((34, 1));
        assert_eq!(space.take_lowest(0), Some(0));
        space.hold_out(&[(10, 2), (32, 2), (34, 1)]);
        assert_eq!(space.take(0), Some(20));
        assert_ne!(space.changed(), &was);
        assert_eq!(space.changed().free_in.iter().copied().collect::<Vec<_>>(), [(30, 5)]);
        // What is held out is claimed from the middle of its run: the run is cut in two.
        space.claim((32, 2));
        assert_eq!(space.free_and_out(), [(0, 2), (10, 2), (20, 1), (30, 2), (34, 1)]);
        assert_eq!(space.changed().free_out.iter().copied().collect::<Vec<_>>(), [(30, 4)]);
        assert_eq!(space.changed().free_in.iter().copied().collect::<Vec<_>>(), [(30, 2), (34, 1)]);
        space.assert_whole();
    }

    #[test]
    #[should_panic(expected = "a count of pages waiting under no commit")]
    fn a_count_under_no_commit_is_not_whole() {
        broken(|space| {
            space.queued_pages.insert(5, 1);
        });
    }
}
